use super::edit::{TestWindow, pump, selection, wide, window_text};
use std::time::Duration;
use trimasel_platform::windows::Win32SendInputEmitter;
use trimasel_platform::{ControlKey, TextEmitter};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SendMessageW};

pub(super) fn check_order(window: &TestWindow) {
    let has_input = || window.has_input();
    // The receiver must pump messages independently. Never pump or pause
    // between emitter calls on the sending thread.
    for (key, initial, expected, caret, rounds) in [
        (ControlKey::Enter, "ab", "ab\r\nX", 5, 20),
        (ControlKey::Left, "ab", "aXb", 2, 20),
        (ControlKey::Backspace, "ab", "aX", 2, 20),
        // Each final character occupies two UTF-16 units. Left must
        // cross the whole pair and Backspace must remove both units.
        (ControlKey::Enter, "a😀", "a😀\r\nX", 6, 20),
        (ControlKey::Left, "a😀", "aX😀", 2, 20),
        (ControlKey::Backspace, "a😀", "aX", 2, 20),
        (ControlKey::Enter, "a𠮷", "a𠮷\r\nX", 6, 20),
        (ControlKey::Left, "a𠮷", "aX𠮷", 2, 20),
        (ControlKey::Backspace, "a𠮷", "aX", 2, 20),
        // At the start of an empty EDIT the caret cannot move.
        (ControlKey::Left, "", "", 0, 1),
    ] {
        for round in 1..=rounds {
            window.check_target(round);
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
            assert_eq!(
                window_text(window.hwnd),
                expected,
                "{key:?} with {initial:?} round {round}"
            );
            assert_eq!(
                selection(window.hwnd),
                (caret, caret),
                "{key:?} with {initial:?} round {round}"
            );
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
}
