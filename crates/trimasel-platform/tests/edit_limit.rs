//! Text limits in a private Windows EDIT. Run on an idle desktop with
//! TRIMASEL_TEST_SENDINPUT=1 and --ignored.
#![cfg(windows)]

#[path = "common/edit.rs"]
mod edit;

use edit::{TestWindow, focused_edit, pump, selection, wide, window_text};
use std::io::{Write, read_to_string};
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use trimasel_platform::windows::Win32SendInputEmitter;
use trimasel_platform::{EmitError, TextEmitter};
use windows_sys::Win32::UI::Controls::{EM_GETLIMITTEXT, EM_GETSEL, EM_SETLIMITTEXT, EM_SETSEL};
use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_GETTEXTLENGTH, WM_SETTEXT};

fn set_limit(window: &TestWindow, limit: usize) {
    let hwnd = window.hwnd;
    // SAFETY: this thread owns the EDIT and neither message takes pointers.
    unsafe {
        SendMessageW(hwnd, EM_SETLIMITTEXT, limit, 0);
        assert_eq!(SendMessageW(hwnd, EM_GETLIMITTEXT, 0, 0), limit as isize);
    }
}

fn prepare(window: &TestWindow, initial: &str, range: (u32, u32), limit: usize) {
    set_limit(window, limit);
    let text = wide(initial);
    let hwnd = window.hwnd;
    // SAFETY: this thread owns the EDIT. The string lives through the
    // synchronous call and both offsets are within the fixture.
    unsafe {
        assert_ne!(SendMessageW(hwnd, WM_SETTEXT, 0, text.as_ptr() as isize), 0);
        SendMessageW(hwnd, EM_SETSEL, range.0 as usize, range.1 as isize);
    }
    assert_eq!(window_text(hwnd), initial);
    assert_eq!(selection(hwnd), range);
}

#[test]
#[ignore = "sends text to a Windows EDIT; requires TRIMASEL_TEST_SENDINPUT=1"]
fn a_commit_must_fit_in_full_before_replacing_a_selection() {
    if let Ok(expect_fit) = std::env::var(SENDER) {
        return send_from_child(expect_fit.parse().unwrap());
    }

    let window = focused_edit();
    let mut emitter = Win32SendInputEmitter::new();
    for (i, (initial, range, word, expected, caret)) in [
        ("abc", (3, 3), "XY", "abcXY", 5),
        ("abc", (1, 2), "😀", "a😀c", 3),
        ("abc", (1, 2), "文𠮷", "a文𠮷c", 4),
        ("abc", (0, 3), "文😀𠮷", "文😀𠮷", 5),
        ("a😀c", (1, 3), "𠮷", "a𠮷c", 3),
        ("a😀𠮷c", (1, 5), "かきくけ", "aかきくけc", 5),
    ]
    .into_iter()
    .enumerate()
    {
        prepare(&window, initial, range, expected.encode_utf16().count());
        window.check_target(i);
        let target = emitter.focus_token().expect("missing test window");
        assert_eq!(target.0, window.hwnd as usize);
        emitter.emit_text_at(target, word).unwrap().unwrap();
        window.check_target(i);
        assert_eq!(window_text(window.hwnd), expected, "case {i}");
        assert_eq!(selection(window.hwnd), (caret, caret), "case {i}");
    }

    for targeted in [false, true] {
        for (i, (initial, range, word, limit)) in [
            ("abc", (3, 3), "XY", 4),
            ("abc", (3, 3), "XY", 3),
            ("abc", (1, 2), "😀", 3),
            ("abc", (1, 2), "文𠮷", 4),
            ("abc", (1, 2), "文𠮷", 3),
            // WM_SETTEXT can put the field over its limit before the edit.
            ("abc", (1, 2), "文𠮷", 2),
            ("abc", (0, 3), "文😀𠮷", 4),
            ("a😀c", (1, 3), "文𠮷", 4),
        ]
        .into_iter()
        .enumerate()
        {
            prepare(&window, initial, range, limit);
            let mut send = || {
                window.check_target(i);
                let target = emitter.focus_token().expect("missing test window");
                assert_eq!(target.0, window.hwnd as usize);
                let result = if targeted {
                    emitter.emit_text_at(target, word).unwrap()
                } else {
                    emitter.emit_text(word)
                };
                window.check_target(i);
                result
            };
            assert!(
                matches!(
                    send(),
                    Err(EmitError::Blocked {
                        inserted: 0,
                        delivered_bytes: 0,
                        ..
                    })
                ),
                "case {i}, targeted={targeted}"
            );
            assert_eq!(window_text(window.hwnd), initial);
            assert_eq!(selection(window.hwnd), range);

            // Clear the test field to make room, then retry the entire run once.
            let units = word.encode_utf16().count();
            if units <= limit {
                prepare(&window, "", (0, 0), limit);
                send().unwrap();
                assert_eq!(window_text(window.hwnd), word);
                assert_eq!(selection(window.hwnd), (units as u32, units as u32));
            }
        }
    }

    // Exercise both a late start and a selection longer than a WORD.
    for (left, selected) in [(1, 2), (65_537, 2), (1, 65_538)] {
        let prefix = "a".repeat(left);
        let initial = format!("{prefix}{}😀b", "x".repeat(selected - 2));
        let range = (left as u32, (left + selected) as u32);
        let expected = format!("{prefix}{REPLACEMENT}b");
        let limit = expected.encode_utf16().count();
        eprintln!("cross-process EDIT selection {range:?}, exact limit {limit}");
        prepare(&window, &initial, range, limit - 1);
        send_across_processes(&window, false);
        assert!(
            window_text(window.hwnd) == initial,
            "changed text at {range:?}"
        );
        assert_eq!(selection(window.hwnd), range);

        // Make room without resetting the text or reselecting anything.
        set_limit(&window, limit);
        send_across_processes(&window, true);
        assert!(
            window_text(window.hwnd) == expected,
            "wrong retry at {range:?}"
        );
        let caret = (limit - 1) as u32;
        assert_eq!(selection(window.hwnd), (caret, caret));
    }

    // An all-zero reply is valid when the caret is at the start.
    prepare(&window, "b", (0, 0), 4);
    send_across_processes(&window, true);
    assert_eq!(window_text(window.hwnd), "文𠮷b");
    assert_eq!(selection(window.hwnd), (3, 3));

    for (query, reply) in [
        (EM_GETLIMITTEXT, 0),
        (WM_GETTEXTLENGTH, -1),
        (EM_GETSEL, 0),           // delayed reply
        (EM_GETSEL, -1),          // no output offsets
        (EM_GETSEL, 0x0002_0001), // packed end disagrees with the actual end
    ] {
        check_unavailable_query(&window, query, reply);
    }
}

fn check_unavailable_query(window: &TestWindow, query: u32, reply: isize) {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Controls::EM_REPLACESEL;
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};

    // The parent dispatches all messages on the thread that owns this EDIT.
    static CHECKING: AtomicBool = AtomicBool::new(false);
    static QUERIED: AtomicBool = AtomicBool::new(false);
    static REPLACED: AtomicBool = AtomicBool::new(false);
    unsafe extern "system" fn intercept(
        hwnd: HWND,
        msg: u32,
        w: usize,
        l: isize,
        query: usize,
        reply: usize,
    ) -> isize {
        if msg == EM_REPLACESEL {
            REPLACED.store(true, Relaxed);
        }
        // The desktop may ask about the selection before the child runs.
        // Delaying that request would time out the child's limit query.
        if msg == EM_GETLIMITTEXT {
            CHECKING.store(true, Relaxed);
        }
        if msg as usize == query && CHECKING.load(Relaxed) {
            QUERIED.store(true, Relaxed);
            if msg == EM_GETSEL && reply == 0 {
                // Exceed the sender's 200 ms budget, then let the EDIT reply.
                std::thread::sleep(Duration::from_millis(400));
            } else {
                if msg == EM_GETSEL && reply == 0x0002_0001 {
                    // SAFETY: let the EDIT fill the real offsets. Override only
                    // the packed value returned to the sender.
                    unsafe { DefSubclassProc(hwnd, msg, w, l) };
                }
                return reply as isize;
            }
        }
        // SAFETY: forward the original message on the window's owner thread.
        unsafe { DefSubclassProc(hwnd, msg, w, l) }
    }

    // Leave room even if the sender mistakenly assumes an empty selection.
    prepare(window, "a😀b", (1, 3), 8);
    CHECKING.store(false, Relaxed);
    QUERIED.store(false, Relaxed);
    REPLACED.store(false, Relaxed);
    let id = query as usize;
    // SAFETY: the parent owns the disposable EDIT. The callback only uses
    // static storage and remains valid if a failed assertion drops the window.
    unsafe {
        assert_ne!(
            SetWindowSubclass(window.hwnd, Some(intercept), id, reply as usize),
            0
        );
    }
    // Reading the selection before the capacity check must still work.
    assert_eq!(selection(window.hwnd), (1, 3));
    assert!(!QUERIED.load(Relaxed));
    eprintln!("cross-process EDIT query {query:#x}, reply {reply}");
    send_across_processes(window, false);
    // SAFETY: remove the same callback and ID on the creating thread.
    unsafe {
        assert_ne!(RemoveWindowSubclass(window.hwnd, Some(intercept), id), 0);
    }
    assert!(QUERIED.load(Relaxed), "query {query:#x} never reached EDIT");
    assert!(!REPLACED.load(Relaxed), "replacement sent after {query:#x}");
    assert_eq!(window_text(window.hwnd), "a😀b");
    assert_eq!(selection(window.hwnd), (1, 3));
    send_across_processes(window, true);
    assert_eq!(window_text(window.hwnd), "a文𠮷b");
    assert_eq!(selection(window.hwnd), (4, 4));
    eprintln!("cross-process EDIT blocked on {query:#x}, retry matched");
}

const SENDER: &str = "TRIMASEL_TEST_EDIT_LIMIT_SENDER";
const REPLACEMENT: &str = "文𠮷";

// Re-enter this test as the sender. Only the parent creates a window. The
// child must see the parent's exact HWND and thread ID on its private pipe.
fn send_from_child(expect_fit: bool) {
    assert_eq!(std::env::var("TRIMASEL_TEST_SENDINPUT").as_deref(), Ok("1"));
    let expected = read_to_string(std::io::stdin()).unwrap();
    let mut emitter = Win32SendInputEmitter::new();
    let target = emitter.focus_token().expect("missing parent EDIT");
    assert_eq!(expected, format!("{} {}", target.0, target.1));
    let result = emitter
        .emit_text_at(target, REPLACEMENT)
        .expect("focus changed");
    if expect_fit {
        result.unwrap();
    } else {
        assert!(matches!(
            result,
            Err(EmitError::Blocked {
                inserted: 0,
                delivered_bytes: 0,
                ..
            })
        ));
    }
}

// Stop the sender if focus changes or the test times out while it is running.
struct Sender(Child);

impl Drop for Sender {
    fn drop(&mut self) {
        if let Ok(None) = self.0.try_wait() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn send_across_processes(window: &TestWindow, expect_fit: bool) {
    window.check_target(0);
    let target = Win32SendInputEmitter::new().focus_token().unwrap();
    assert_eq!(target.0, window.hwnd as usize);
    let mut sender = Sender(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--nocapture",
                "--exact",
                "a_commit_must_fit_in_full_before_replacing_a_selection",
            ])
            .env(SENDER, expect_fit.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let child = &mut sender.0;
    write!(child.stdin.take().unwrap(), "{} {}", target.0, target.1).unwrap();

    // The EDIT's owner must dispatch the child's synchronous messages.
    assert!(
        pump(
            Duration::from_secs(10),
            || window.check_target(1),
            || child.try_wait().unwrap().is_some(),
        ),
        "sender timed out"
    );
    let status = child.wait().unwrap();
    assert!(status.success(), "sender failed: {status}");
    window.check_target(2);
}
