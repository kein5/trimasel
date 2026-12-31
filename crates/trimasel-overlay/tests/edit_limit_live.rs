//! Opt-in desktop test. The conversion engine and VR controllers are simulated.
#![cfg(windows)]

mod common;
#[path = "../../trimasel-platform/tests/common/edit.rs"]
mod edit;

use std::{sync::mpsc, time::Duration};

use common::{FakeEngine, Rig};
use edit::{TestWindow, focused_edit, pump, selection, wide, window_text};
use trimasel_conversion::{ConversionEngine, Key, SessionHandle};
use trimasel_overlay::{EmitterSink, EngineHost, KeyboardController, Settings};
use trimasel_platform::windows::Win32SendInputEmitter;
use trimasel_ui::{KeyKind, Target};
use trimasel_vr::Hand;
use windows_sys::Win32::UI::Controls::{EM_GETLIMITTEXT, EM_SETLIMITTEXT, EM_SETSEL};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SendMessageW, WM_SETTEXT};

const RETRY: Target = Target::PanelButton(0);
const DISCARD: Target = Target::PanelButton(1);

#[derive(Clone, Copy)]
enum NoticeAction {
    Click(Hand, Target),
    HoldDuringRetry(Hand, Target),
    Release(Hand),
}

#[test]
#[ignore = "injects real keyboard input on Windows; requires TRIMASEL_TEST_SENDINPUT=1"]
fn making_room_and_retrying_preserves_the_prefix_and_does_not_repeat_keys() {
    let window = focused_edit();
    let word = "文𠮷";
    for prefix in ["", "ab\r\n", "ab\t"] {
        // The leading x leaves the field one UTF-16 unit short.
        let expected = format!("{prefix}{word}");
        let limit = expected.encode_utf16().count();
        let seed = |text: &str| {
            window.check_target(0);
            let end = text.encode_utf16().count();
            // SAFETY: this thread owns the EDIT and the text is copied synchronously.
            unsafe {
                SendMessageW(window.hwnd, EM_SETLIMITTEXT, limit, 0);
                SendMessageW(window.hwnd, WM_SETTEXT, 0, wide(text).as_ptr() as isize);
                SendMessageW(window.hwnd, EM_SETSEL, end, end as isize);
            }
            assert_eq!(window_text(window.hwnd), text);
            assert_eq!(selection(window.hwnd), (end as u32, end as u32));
        };
        seed("x");
        exercise_notice(&window, &expected, &[word], |_| {
            assert_eq!(window_text(window.hwnd), format!("x{prefix}"));
            seed(prefix);
            NoticeAction::Click(Hand::Left, RETRY)
        });
        window.check_target(2);
        assert_eq!(window_text(window.hwnd), expected);
        assert_eq!(selection(window.hwnd), (limit as u32, limit as u32));
    }

    // Keep all cases on the same EDIT to avoid competing for focus.
    for hand in Hand::ALL {
        for choice in [RETRY, DISCARD] {
            retry_in_stages(&window, hand, choice);
        }
    }
}

fn retry_in_stages(window: &TestWindow, held: Hand, choice: Target) {
    let set_limit = |units: usize| {
        // SAFETY: this thread owns the EDIT. Neither message takes a pointer.
        unsafe {
            SendMessageW(window.hwnd, EM_SETLIMITTEXT, units, 0);
            assert_eq!(
                SendMessageW(window.hwnd, EM_GETLIMITTEXT, 0, 0),
                units as isize
            );
        }
    };
    window.check_target(0);
    set_limit(7);
    // SAFETY: the EDIT copies the test string synchronously. Select only the emoji.
    unsafe {
        SendMessageW(window.hwnd, WM_SETTEXT, 0, wide("x😀y").as_ptr() as isize);
        SendMessageW(window.hwnd, EM_SETSEL, 1, 3);
    }
    assert_eq!(window_text(window.hwnd), "x😀y");
    assert_eq!(selection(window.hwnd), (1, 3));

    // Only the emoji remains after the other hand retries at limit 11.
    // Make room for it before releasing the old button, so a stale retry
    // would actually reach the EDIT.
    exercise_notice(
        window,
        "ab\t文𠮷\r\n😀",
        &["文𠮷\r\n😀", "文𠮷\r\n😀", "😀", "😀"],
        |step| {
            let (text, caret, next_limit, action) = [
                ("xab\ty", 4, None, NoticeAction::Click(held.other(), RETRY)),
                (
                    "xab\ty",
                    4,
                    Some(11),
                    NoticeAction::HoldDuringRetry(held, choice),
                ),
                ("xab\t文𠮷\r\ny", 9, Some(12), NoticeAction::Release(held)),
                ("xab\t文𠮷\r\ny", 9, None, NoticeAction::Click(held, choice)),
            ][step];
            assert_eq!(window_text(window.hwnd), text, "before action {step}");
            assert_eq!(selection(window.hwnd), (caret, caret));
            if let Some(limit) = next_limit {
                set_limit(limit);
            }
            action
        },
    );
    window.check_target(4);
    let (text, caret) = if choice == RETRY {
        ("xab\t文𠮷\r\n😀y", 11)
    } else {
        ("xab\t文𠮷\r\ny", 9)
    };
    assert_eq!(window_text(window.hwnd), text);
    assert_eq!(selection(window.hwnd), (caret, caret));
}

fn exercise_notice(
    window: &TestWindow,
    text: &str,
    blocked: &[&str],
    mut before_action: impl FnMut(usize) -> NoticeAction,
) {
    let target = window.hwnd as usize;
    let wait = Duration::from_secs(10);
    std::thread::scope(|scope| {
        let (paused, notice) = mpsc::channel();
        let (resume, ready) = mpsc::channel();
        let worker = scope.spawn(move || {
            let (mut engine, calls) = FakeEngine::new();
            for ch in text.chars() {
                engine
                    .send_key(SessionHandle(1), Key::Char(ch).into())
                    .unwrap();
            }
            let controller = KeyboardController::new(
                EngineHost::ready(Box::new(engine)),
                Box::new(EmitterSink::new(Win32SendInputEmitter::new())),
            );
            let mut rig = Rig::with_controller(
                Settings::default(),
                None,
                controller,
                Default::default(),
                calls,
            );
            // SAFETY: the query returns only the foreground window handle.
            let check = || assert_eq!(unsafe { GetForegroundWindow() } as usize, target);
            check();
            rig.click(Hand::Right, rig.kind(KeyKind::Enter));
            for &suffix in blocked {
                assert_eq!(rig.app.controller().undelivered(), suffix);
                assert!(rig.app.shown_view().unwrap().panel.is_some());
                paused.send(()).unwrap();
                let action = ready.recv_timeout(wait).unwrap();
                check();
                match action {
                    NoticeAction::Click(hand, button) => rig.click(hand, button),
                    NoticeAction::HoldDuringRetry(hand, button) => {
                        rig.aim(hand, button);
                        rig.trigger(hand, 1.0);
                        assert_eq!(
                            rig.app.shown_view().unwrap().pressed[hand.index()],
                            Some(button)
                        );
                        rig.click(hand.other(), RETRY);
                    }
                    NoticeAction::Release(hand) => rig.trigger(hand, 0.0),
                }
            }
            assert!(rig.app.controller().undelivered().is_empty());
            assert!(rig.app.shown_view().unwrap().panel.is_none());
        });
        // Dispatch real Enter and Tab messages while the emitter waits.
        let guard = || window.check_target(1);
        for attempt in 0..blocked.len() {
            assert!(pump(wait, guard, || worker.is_finished()
                || notice.try_recv().is_ok()));
            if worker.is_finished() {
                break; // Propagate the worker's assertion below.
            }
            resume.send(before_action(attempt)).unwrap();
        }
        assert!(pump(wait, guard, || worker.is_finished()));
        worker.join().unwrap();
    });
}
