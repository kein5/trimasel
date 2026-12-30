//! Exact fits in a private Windows EDIT. Run on an idle desktop with
//! TRIMASEL_TEST_SENDINPUT=1 and --ignored.
#![cfg(windows)]

#[path = "common/edit.rs"]
mod edit;

use edit::{TestWindow, focused_edit, selection, wide, window_text};
use trimasel_platform::TextEmitter;
use trimasel_platform::windows::Win32SendInputEmitter;
use windows_sys::Win32::UI::Controls::{EM_GETLIMITTEXT, EM_SETLIMITTEXT, EM_SETSEL};
use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_SETTEXT};

fn prepare(window: &TestWindow, initial: &str, range: (u32, u32), limit: usize) {
    let text = wide(initial);
    let hwnd = window.hwnd;
    // SAFETY: this thread owns the EDIT. The string lives through the
    // synchronous call and both offsets are within the fixture.
    unsafe {
        SendMessageW(hwnd, EM_SETLIMITTEXT, limit, 0);
        assert_eq!(SendMessageW(hwnd, EM_GETLIMITTEXT, 0, 0), limit as isize);
        assert_ne!(SendMessageW(hwnd, WM_SETTEXT, 0, text.as_ptr() as isize), 0);
        SendMessageW(hwnd, EM_SETSEL, range.0 as usize, range.1 as isize);
    }
    assert_eq!(window_text(hwnd), initial);
    assert_eq!(selection(hwnd), range);
}

#[test]
#[ignore = "sends text to a Windows EDIT; requires TRIMASEL_TEST_SENDINPUT=1"]
fn a_commit_can_fill_the_last_utf16_unit_after_replacing_a_selection() {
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
}
