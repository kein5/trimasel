use super::edit::{TestWindow, pump, selection, wide, window_text};
use std::time::Duration;
use trimasel_platform::windows::Win32SendInputEmitter;
use trimasel_platform::{ControlKey, TextEmitter};
use windows_sys::Win32::UI::Controls::EM_SETSEL;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SendMessageW};

pub(super) fn check_order(window: &TestWindow) {
    let has_input = || window.has_input();
    let middle = Some((1, 3));
    let beginning = Some((0, 0));
    // The receiver must pump messages independently. Never pump or pause
    // between emitter calls on the sending thread.
    for (key, initial, range, expected, caret, rounds) in [
        (ControlKey::Enter, "ab", None, Some("ab\r\nX"), 5, 20),
        (ControlKey::Left, "ab", None, Some("aXb"), 2, 20),
        (ControlKey::Backspace, "ab", None, Some("aX"), 2, 20),
        // Each final character occupies two UTF-16 units. Left must
        // cross the whole pair and Backspace must remove both units.
        (ControlKey::Enter, "a😀", None, Some("a😀\r\nX"), 6, 20),
        (ControlKey::Left, "a😀", None, Some("aX😀"), 2, 20),
        (ControlKey::Backspace, "a😀", None, Some("aX"), 2, 20),
        (ControlKey::Enter, "a𠮷", None, Some("a𠮷\r\nX"), 6, 20),
        (ControlKey::Left, "a𠮷", None, Some("aX𠮷"), 2, 20),
        (ControlKey::Backspace, "a𠮷", None, Some("aX"), 2, 20),
        // Select one surrogate pair between two ASCII characters.
        (ControlKey::Enter, "a😀b", middle, Some("a\r\nXb"), 4, 20),
        (ControlKey::Left, "a😀b", middle, Some("aX😀b"), 2, 20),
        (ControlKey::Backspace, "a😀b", middle, Some("aXb"), 2, 20),
        (ControlKey::Enter, "a𠮷b", middle, Some("a\r\nXb"), 4, 20),
        (ControlKey::Left, "a𠮷b", middle, Some("aX𠮷b"), 2, 20),
        (ControlKey::Backspace, "a𠮷b", middle, Some("aXb"), 2, 20),
        // None for the expected text means X must be withheld and the
        // original text preserved, even when the field is not empty.
        (ControlKey::Left, "", None, None, 0, 1),
        (ControlKey::Backspace, "", None, None, 0, 1),
        (ControlKey::Left, "ab", beginning, None, 0, 1),
        (ControlKey::Backspace, "ab", beginning, None, 0, 1),
        (ControlKey::Enter, "ab", beginning, Some("\r\nXab"), 3, 20),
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
            let mut sender = std::thread::scope(|scope| {
                let worker = scope.spawn(move || {
                    let mut sender = Win32SendInputEmitter::new();
                    // SAFETY: this only queries the current foreground window.
                    assert_eq!(unsafe { GetForegroundWindow() } as usize, target);
                    if range.is_none() {
                        sender.emit_text(initial).unwrap();
                    }
                    sender.emit_control(key).unwrap();
                    let result = sender.emit_text("X");
                    if expected.is_none() {
                        assert!(result.unwrap_err().nothing_delivered());
                    } else {
                        result.unwrap();
                    }
                    sender
                });
                assert!(pump(
                    Duration::from_secs(4),
                    || assert!(has_input()),
                    || worker.is_finished()
                ));
                worker.join().unwrap()
            });
            assert!(has_input());
            assert_eq!(
                window_text(window.hwnd),
                expected.unwrap_or(initial),
                "{key:?} with {initial:?} range {range:?} round {round}"
            );
            assert_eq!(
                selection(window.hwnd),
                (caret, caret),
                "{key:?} with {initial:?} range {range:?} round {round}"
            );
            if expected.is_none() {
                // Move between a and b so a replayed Left or Backspace
                // would change the result. An empty field stays at zero.
                let (at, retried) = match initial {
                    "" => (0_u32, "X"),
                    "ab" => (1, "aXb"),
                    _ => unreachable!("missing retry expectation"),
                };
                window.check_target(round);
                // SAFETY: both offsets are within the owned EDIT.
                unsafe { SendMessageW(window.hwnd, EM_SETSEL, at as usize, at as isize) };
                assert_eq!(selection(window.hwnd), (at, at));
                window.check_target(round);
                sender.emit_text("X").unwrap();
                assert!(has_input());
                assert_eq!(window_text(window.hwnd), retried);
                assert_eq!(selection(window.hwnd), (at + 1, at + 1));
            }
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
        println!("{key:?} with {initial:?} range {range:?}: {rounds} checks passed");
    }
}
