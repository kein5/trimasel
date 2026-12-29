use super::edit::{TestWindow, pump, selection, wide, window_text};
use std::time::Duration;
use trimasel_platform::windows::Win32SendInputEmitter;
use trimasel_platform::{ControlKey, TextEmitter};
use windows_sys::Win32::UI::Controls::EM_SETSEL;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SendMessageW};

pub(super) fn check_order(window: &TestWindow) {
    let has_input = || window.has_input();
    // The receiver must pump messages independently. Never pump or pause
    // between emitter calls on the sending thread.
    for (key, initial, range, expected, caret, rounds) in [
        (ControlKey::Enter, "ab", None, "ab\r\nX", 5, 20),
        (ControlKey::Left, "ab", None, "aXb", 2, 20),
        (ControlKey::Backspace, "ab", None, "aX", 2, 20),
        // Each final character occupies two UTF-16 units. Left must
        // cross the whole pair and Backspace must remove both units.
        (ControlKey::Enter, "a😀", None, "a😀\r\nX", 6, 20),
        (ControlKey::Left, "a😀", None, "aX😀", 2, 20),
        (ControlKey::Backspace, "a😀", None, "aX", 2, 20),
        (ControlKey::Enter, "a𠮷", None, "a𠮷\r\nX", 6, 20),
        (ControlKey::Left, "a𠮷", None, "aX𠮷", 2, 20),
        (ControlKey::Backspace, "a𠮷", None, "aX", 2, 20),
        // Select one surrogate pair between two ASCII characters.
        (ControlKey::Enter, "a😀b", Some((1, 3)), "a\r\nXb", 4, 20),
        (ControlKey::Left, "a😀b", Some((1, 3)), "aX😀b", 2, 20),
        (ControlKey::Backspace, "a😀b", Some((1, 3)), "aXb", 2, 20),
        (ControlKey::Enter, "a𠮷b", Some((1, 3)), "a\r\nXb", 4, 20),
        (ControlKey::Left, "a𠮷b", Some((1, 3)), "aX𠮷b", 2, 20),
        (ControlKey::Backspace, "a𠮷b", Some((1, 3)), "aXb", 2, 20),
        // At the start of an empty EDIT the caret cannot move.
        (ControlKey::Left, "", None, "", 0, 1),
    ] {
        for round in 1..=rounds {
            window.check_target(round);
            if let Some((start, end)) = range {
                Win32SendInputEmitter::new().emit_text(initial).unwrap();
                // SAFETY: the test owns this EDIT and both offsets are in bounds.
                unsafe { SendMessageW(window.hwnd, EM_SETSEL, start as usize, end as isize) };
                assert_eq!(window_text(window.hwnd), initial);
                assert_eq!(selection(window.hwnd), (start, end));
                window.check_target(round);
            }
            let target = window.hwnd as usize;
            std::thread::scope(|scope| {
                let worker = scope.spawn(move || {
                    let mut sender = Win32SendInputEmitter::new();
                    // SAFETY: this only queries the current foreground window.
                    assert_eq!(unsafe { GetForegroundWindow() } as usize, target);
                    if range.is_none() {
                        sender.emit_text(initial).unwrap();
                    }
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
