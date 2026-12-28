//! Live Generic-mode check on Windows: `Win32SendInputEmitter` types into a
//! multi-line Win32 edit window owned by this test, and the test reads the
//! window text and selection back after each step.
//!
//! The test injects real keyboard input, so it requires both `--ignored`
//! and `TRIMASEL_TEST_SENDINPUT=1`. Run it
//! in a desktop session and leave the keyboard and mouse alone for the few
//! seconds it takes:
//!
//! ```bat
//! set TRIMASEL_TEST_SENDINPUT=1
//! cargo test -p trimasel-platform --test send_input_live -- --ignored --nocapture
//! ```
//!
//! The test requires both foreground and keyboard focus before typing.
//! It stops on any observed loss of either. The window has
//! no Windows IME context, so the result shows what the emitter sends, not
//! how an IME treats it.

#![cfg(windows)]

use std::time::{Duration, Instant};

use trimasel_platform::windows::Win32SendInputEmitter;
use trimasel_platform::{ControlKey, TextEmitter};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows_sys::Win32::UI::Controls::{EM_GETSEL, EM_SETREADONLY, EM_SETSEL, EM_UNDO};
use windows_sys::Win32::UI::Input::Ime::{
    HIMC, ImmAssociateContext, ImmGetContext, ImmReleaseContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, CreateWindowExW, DestroyWindow, DispatchMessageW, ES_AUTOVSCROLL, ES_MULTILINE,
    GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW, MSG, PM_REMOVE, PeekMessageW,
    SW_SHOW, SendMessageW, SetForegroundWindow, ShowWindow, TranslateMessage, WS_CHILD,
    WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

/// One action and the full window text expected after it.
enum Step<'a> {
    Text(&'a str),
    Key(ControlKey),
}

// Expected text and collapsed selection offset in UTF-16 code units.
const STEPS: &[(Step<'static>, &str, u32)] = &[
    (Step::Text("ac"), "ac", 2),
    (Step::Key(ControlKey::Left), "ac", 1),
    (Step::Text("b"), "abc", 2),
    (Step::Key(ControlKey::Home), "abc", 0),
    (Step::Text("かな漢字"), "かな漢字abc", 4),
    (Step::Key(ControlKey::End), "かな漢字abc", 7),
    (Step::Key(ControlKey::Backspace), "かな漢字ab", 6),
    (Step::Key(ControlKey::Home), "かな漢字ab", 0),
    (Step::Key(ControlKey::Delete), "な漢字ab", 0),
    (Step::Key(ControlKey::End), "な漢字ab", 5),
    (Step::Text(" 😀𠮷"), "な漢字ab 😀𠮷", 10),
    (Step::Key(ControlKey::Enter), "な漢字ab 😀𠮷\r\n", 12),
    (Step::Key(ControlKey::Tab), "な漢字ab 😀𠮷\r\n\t", 13),
    (Step::Text("x"), "な漢字ab 😀𠮷\r\n\tx", 14),
    (Step::Key(ControlKey::Left), "な漢字ab 😀𠮷\r\n\tx", 13),
    (Step::Key(ControlKey::Right), "な漢字ab 😀𠮷\r\n\tx", 14),
    (Step::Text("!"), "な漢字ab 😀𠮷\r\n\tx!", 15),
];

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn owns_input(target: HWND, foreground: HWND, focus: HWND) -> bool {
    !target.is_null() && foreground == target && focus == target
}

#[test]
fn foreground_alone_does_not_authorize_input() {
    // Stand-in identities only. No window is created and no keys are sent.
    let mut handles = [0u8; 2];
    let target = std::ptr::from_mut(&mut handles[0]).cast();
    let other = std::ptr::from_mut(&mut handles[1]).cast();
    let none = std::ptr::null_mut();
    assert!(owns_input(target, target, target));
    assert!(!owns_input(target, target, other));
    assert!(!owns_input(target, target, none));
    assert!(!owns_input(target, other, target));
    assert!(!owns_input(none, none, none));
}

fn ime_detached(context: HIMC, release: impl FnOnce(HIMC)) -> bool {
    if context.is_null() {
        return true;
    }
    release(context);
    false
}

#[test]
fn an_attached_ime_stops_input_and_releases_the_borrowed_context() {
    assert!(ime_detached(std::ptr::null_mut(), |_| panic!("no context")));
    let mut token = 0u8;
    let attached = std::ptr::from_mut(&mut token).cast();
    let mut released = None;
    assert!(!ime_detached(attached, |ctx| released = Some(ctx)));
    assert_eq!(released, Some(attached));
}

/// The test window; restores its IME context and destroys it on drop.
struct TestWindow {
    hwnd: HWND,
    old_ime: HIMC,
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: `hwnd` is a window created by this thread; `old_ime` is the
        // context it had before the test detached it.
        unsafe {
            ImmAssociateContext(self.hwnd, self.old_ime);
            DestroyWindow(self.hwnd);
        }
    }
}

/// Dispatches this thread's messages until `done` holds or `limit` passes.
fn pump(limit: Duration, guard: impl Fn(), done: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    pump_until(
        || Instant::now() >= deadline,
        guard,
        || dispatch_one().is_some(),
        done,
    )
}

fn dispatch_one() -> Option<MSG> {
    // SAFETY: MSG is plain data; PeekMessageW fills it before use.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    // SAFETY: msg is writable. A null window reads this thread's messages.
    if unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } == 0 {
        return None;
    }
    // SAFETY: PeekMessageW supplied the message.
    unsafe {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    Some(msg)
}

fn pump_until(
    expired: impl Fn() -> bool,
    guard: impl Fn(),
    mut dispatch: impl FnMut() -> bool,
    done: impl Fn() -> bool,
) -> bool {
    // Keep checking the deadline even when the queue never empties.
    while !expired() {
        // A later message may restore focus before the queue drains.
        guard();
        if dispatch() {
            continue;
        }
        if done() {
            return !expired();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn a_busy_queue_cannot_extend_the_input_deadline() {
    let remaining = std::cell::Cell::new(3u32);
    assert!(!pump_until(
        || remaining.get() == 0,
        || {},
        || {
            remaining.set(remaining.get().checked_sub(1).expect("past deadline"));
            true
        },
        || panic!("queue is still busy"),
    ));
    assert_eq!(remaining.get(), 0);
}

#[test]
#[should_panic(expected = "focus lost during dispatch")]
fn a_busy_queue_cannot_hide_a_temporary_focus_loss() {
    let dispatched = std::cell::Cell::new(0);
    pump_until(
        || false,
        || assert_ne!(dispatched.get(), 1, "focus lost during dispatch"),
        || {
            dispatched.set(dispatched.get() + 1);
            dispatched.get() <= 2
        },
        || true,
    );
}

#[test]
fn input_must_match_before_the_deadline() {
    let expired = std::cell::Cell::new(false);
    assert!(pump_until(|| false, || {}, || false, || true));
    assert!(!pump_until(
        || expired.get(),
        || {},
        || false,
        || {
            expired.set(true);
            true
        },
    ));
}

// A zero result can mean the window station denies clipboard access.
// Two unavailable readings are not evidence that the clipboard stayed unchanged.
fn checked_sequence(value: u32) -> std::num::NonZeroU32 {
    std::num::NonZeroU32::new(value).expect("clipboard sequence number unavailable")
}

#[test]
#[should_panic(expected = "clipboard sequence number unavailable")]
fn unavailable_clipboard_reading_stops_the_check() {
    checked_sequence(0);
}

#[test]
fn valid_clipboard_readings_keep_their_identity() {
    assert_eq!(checked_sequence(1), checked_sequence(1));
    assert_ne!(checked_sequence(1), checked_sequence(u32::MAX));
}

fn window_text(hwnd: HWND) -> String {
    // SAFETY: `hwnd` is a live window of this thread.
    let len = unsafe { GetWindowTextLengthW(hwnd) }.max(0) as usize;
    let mut buf = vec![0u16; len + 1];
    // SAFETY: `buf` has room for `buf.len()` UTF-16 units.
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..n])
}

// A packed return value of zero can also mean a caret at the start.
// Require the control to supply both offsets before comparing them.
fn read_selection(query: impl FnOnce(&mut u32, &mut u32)) -> Option<(u32, u32)> {
    let (mut start, mut end) = (u32::MAX, u32::MAX);
    query(&mut start, &mut end);
    (start != u32::MAX && end != u32::MAX).then_some((start, end))
}

fn selection(hwnd: HWND) -> (u32, u32) {
    read_selection(|start, end| {
        // SAFETY: the EDIT control belongs to this thread. Both writable
        // DWORDs remain live until the synchronous call returns.
        unsafe {
            SendMessageW(
                hwnd,
                EM_GETSEL,
                std::ptr::from_mut(start) as usize,
                std::ptr::from_mut(end) as isize,
            );
        }
    })
    .expect("the test window did not return both selection offsets")
}

#[test]
fn missing_selection_is_distinct_from_a_caret_at_zero() {
    assert_eq!(read_selection(|_, _| {}), None);
    assert_eq!(read_selection(|start, _| *start = 0), None);
    assert_eq!(read_selection(|_, end| *end = 0), None);
    for (first, last) in [(0, 0), (3, 5), (65536, 65537)] {
        assert_eq!(
            read_selection(|start, end| {
                *start = first;
                *end = last;
            }),
            Some((first, last))
        );
    }
}

#[test]
#[ignore = "injects real keyboard input on Windows; requires TRIMASEL_TEST_SENDINPUT=1"]
fn types_text_and_editing_keys_into_the_focused_window() {
    assert!(
        std::env::var_os("TRIMASEL_TEST_SENDINPUT").is_some_and(|v| v == "1"),
        "set TRIMASEL_TEST_SENDINPUT=1 to inject real keyboard input"
    );

    let class = wide("EDIT");
    let empty = wide("");
    // SAFETY: `class` and `empty` are NUL-terminated; a top-level window
    // needs no parent, menu, or instance for the system EDIT class.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            empty.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE | ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            640,
            240,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    assert!(!hwnd.is_null(), "CreateWindowExW failed");
    // SAFETY: `hwnd` was just created by this thread.
    let old_ime = unsafe { ImmAssociateContext(hwnd, std::ptr::null_mut()) };
    let window = TestWindow { hwnd, old_ime };
    // SAFETY: `hwnd` is a live window of this thread.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
    }
    // SAFETY: both queries run on the thread that owns the EDIT window.
    let has_input = || unsafe { owns_input(window.hwnd, GetForegroundWindow(), GetFocus()) };
    assert!(
        pump(Duration::from_millis(500), || {}, has_input),
        "test window did not acquire foreground and keyboard focus; no input sent"
    );

    // SAFETY: plain query.
    let clipboard_before = checked_sequence(unsafe { GetClipboardSequenceNumber() });
    // The receiver must pump messages independently. Never pump or pause
    // between emitter calls on the sending thread.
    for (key, initial, expected, rounds) in [
        (ControlKey::Enter, "ab", "ab\r\nX", 20),
        (ControlKey::Left, "ab", "aXb", 20),
        (ControlKey::Backspace, "ab", "aX", 20),
        // At the start of an empty EDIT the caret cannot move.
        (ControlKey::Left, "", "", 1),
    ] {
        for round in 1..=rounds {
            assert!(has_input());
            let target = window.hwnd as usize;
            std::thread::scope(|scope| {
                let worker = scope.spawn(move || {
                    let mut sender = Win32SendInputEmitter::new();
                    // SAFETY: this only queries the current foreground window.
                    assert_eq!(unsafe { GetForegroundWindow() } as usize, target);
                    sender.emit_text(initial).unwrap();
                    sender.emit_control(key).unwrap();
                    let result = sender.emit_text("X");
                    if expected.is_empty() {
                        assert!(result.unwrap_err().nothing_delivered());
                    } else {
                        result.unwrap();
                    }
                });
                assert!(pump(
                    Duration::from_secs(4),
                    || assert!(has_input()),
                    || worker.is_finished()
                ));
                worker.join().unwrap();
            });
            assert!(has_input());
            assert_eq!(window_text(window.hwnd), expected, "{key:?} round {round}");
            // SAFETY: the owned EDIT copies the empty string synchronously.
            unsafe {
                SendMessageW(
                    window.hwnd,
                    windows_sys::Win32::UI::WindowsAndMessaging::WM_SETTEXT,
                    0,
                    wide("").as_ptr() as isize,
                )
            };
            assert!(window_text(window.hwnd).is_empty());
        }
        println!("{key:?} with {initial:?}: {rounds} checks passed");
    }

    let mut emitter = Win32SendInputEmitter::new();
    // A short surrogate pair can arrive intact even when a long burst fails.
    // Send the entire mixed sample in one call, then verify the trailing caret.
    let burst = "a😀𠮷日本語".repeat(64);
    let (_, prefix, offset) = STEPS.last().unwrap();
    let full = format!("{prefix}{burst}");
    let tail = (Step::Text(&burst), full.as_str(), offset + 512);
    for (i, (step, expected, caret)) in STEPS.iter().chain([&tail]).enumerate() {
        assert!(
            has_input(),
            "step {i}: focus moved away; leave the keyboard and mouse alone during the test"
        );
        // SAFETY: the EDIT belongs to this thread. Return any context
        // obtained from it to the same window before failing the check.
        let detached = unsafe {
            ime_detached(ImmGetContext(window.hwnd), |ctx| {
                ImmReleaseContext(window.hwnd, ctx);
            })
        };
        assert!(detached, "step {i}: the test window has an IME context");
        match step {
            Step::Text(t) => emitter.emit_text(t),
            Step::Key(k) => emitter.emit_control(*k),
        }
        .unwrap_or_else(|e| panic!("step {i}: {e}"));
        let range = (*caret, *caret);
        let matched = pump(
            Duration::from_secs(2),
            || {
                assert!(has_input(), "step {i}: lost focus while waiting for input");
            },
            || window_text(window.hwnd) == *expected && selection(window.hwnd) == range,
        );
        assert_eq!(window_text(window.hwnd), *expected, "step {i}");
        assert_eq!(selection(window.hwnd), range, "step {i}: selection");
        assert!(
            matched,
            "step {i}: text and selection did not match in time"
        );
    }

    // Clear between rounds so a stale value cannot satisfy the next comparison.
    for round in 1..=20 {
        assert!(has_input());
        // SAFETY: both messages target this thread's EDIT. The empty
        // NUL-terminated buffer remains live through the synchronous call.
        unsafe {
            SendMessageW(window.hwnd, EM_SETSEL, 0, -1);
            SendMessageW(
                window.hwnd,
                windows_sys::Win32::UI::Controls::EM_REPLACESEL,
                0,
                empty.as_ptr() as isize,
            );
        }
        assert!(window_text(window.hwnd).is_empty());
        assert!(has_input());
        emitter.emit_text(&burst).unwrap();
        // Read before pumping keyboard input to verify synchronous replacement.
        assert_eq!(window_text(window.hwnd), burst, "round {round}");
        assert_eq!(selection(window.hwnd), (512, 512));
        println!("EDIT round {round}: 512 UTF-16 units matched");
    }
    // The first sample starts with "a😀𠮷日本語". Select the two
    // supplementary characters, leaving both neighbours in place.
    assert!(has_input());
    // SAFETY: these offsets are UTF-16 boundaries in this thread's EDIT.
    unsafe { SendMessageW(window.hwnd, EM_SETSEL, 1, 5) };
    assert_eq!(selection(window.hwnd), (1, 5));
    assert!(has_input());
    emitter.emit_text("漢😀").unwrap();
    let replaced = burst.replacen("😀𠮷", "漢😀", 1);
    assert_eq!(window_text(window.hwnd), replaced);
    assert_eq!(selection(window.hwnd), (4, 4));

    // SAFETY: synchronous messages with scalar arguments to our own EDIT.
    unsafe {
        assert_ne!(SendMessageW(window.hwnd, EM_UNDO, 0, 0), 0);
        assert_ne!(SendMessageW(window.hwnd, EM_SETREADONLY, 1, 0), 0);
    }
    assert_eq!(window_text(window.hwnd), burst);
    let before = selection(window.hwnd);
    assert!(has_input());
    let err = emitter.emit_text("拒否").unwrap_err();
    assert!(err.nothing_delivered());
    assert_eq!(window_text(window.hwnd), burst);
    assert_eq!(selection(window.hwnd), before);

    // Keep the same foreground window while the focused EDIT changes.
    let make_child = |name: &str| {
        let name = wide(name);
        // SAFETY: the parent belongs to this thread and outlives the child.
        // Both strings are terminated and the system classes need no instance.
        let child = unsafe {
            CreateWindowExW(
                0,
                name.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                200,
                32,
                hwnd,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!child.is_null());
        TestWindow {
            hwnd: child,
            // SAFETY: the child belongs to this thread. Its guard restores the IME on drop.
            old_ime: unsafe { ImmAssociateContext(child, std::ptr::null_mut()) },
        }
    };
    let child = make_child("EDIT");
    assert!(has_input());
    // SAFETY: only direct focus to our child and check both handles before sending.
    unsafe {
        SetFocus(child.hwnd);
        assert_eq!(GetForegroundWindow(), hwnd);
        assert_eq!(GetFocus(), child.hwnd);
    }
    emitter.emit_text("入力😀").unwrap();
    assert_eq!(window_text(child.hwnd), "入力😀");
    assert_eq!(window_text(hwnd), burst);
    // SAFETY: restore focus within the same foreground window.
    unsafe {
        assert_eq!(GetForegroundWindow(), hwnd);
        assert_eq!(GetFocus(), child.hwnd);
        SetFocus(hwnd);
    }
    assert!(has_input());
    assert!(emitter.emit_text("拒否").unwrap_err().nothing_delivered());
    assert_eq!(window_text(child.hwnd), "入力😀");
    assert_eq!(window_text(hwnd), burst);

    // STATIC is not an edit control. Its thread must receive the fallback
    // keystrokes as WM_CHAR, including both halves of each surrogate pair.
    let other = make_child("STATIC");
    assert!(has_input());
    // SAFETY: both handles belong to this thread.
    unsafe { SetFocus(other.hwnd) };
    // SAFETY: query focus on the thread that owns both windows.
    let check_focus = || unsafe {
        assert_eq!(GetForegroundWindow(), hwnd);
        assert_eq!(GetFocus(), other.hwnd);
    };
    let sample = "a😀𠮷日本語";
    let expected: Vec<_> = sample.encode_utf16().collect();
    let mut units = Vec::new();
    check_focus();
    emitter.emit_text(sample).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        check_focus();
        assert!(Instant::now() < deadline, "missing fallback input");
        if let Some(msg) = dispatch_one() {
            if msg.hwnd == other.hwnd
                && msg.message == windows_sys::Win32::UI::WindowsAndMessaging::WM_CHAR
            {
                units.push(u16::try_from(msg.wParam).unwrap());
            }
        } else if units.len() >= expected.len() {
            break;
        } else {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    assert_eq!(units, expected);
    assert_eq!(window_text(child.hwnd), "入力😀");
    assert_eq!(window_text(hwnd), burst);
    // SAFETY: restore focus to the parent owned by this thread.
    unsafe { SetFocus(hwnd) };

    assert!(has_input(), "the emitter must not move focus");
    // SAFETY: plain query.
    let clipboard_after = checked_sequence(unsafe { GetClipboardSequenceNumber() });
    assert_eq!(
        clipboard_before, clipboard_after,
        "the clipboard changed while typing (D7)"
    );
}
