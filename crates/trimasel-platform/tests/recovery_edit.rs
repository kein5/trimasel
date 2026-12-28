//! Opt-in replay of a fixed Zenz recovery sequence in a private Windows EDIT.
//! Run on an idle desktop with TRIMASEL_TEST_SENDINPUT=1 and --ignored.
#![cfg(windows)]

#[path = "common/edit.rs"]
mod edit;
use edit::{focused_edit, selection, window_text};
use trimasel_platform::TextEmitter;
use trimasel_platform::windows::Win32SendInputEmitter;

#[test]
#[ignore = "sends text to a Windows EDIT; requires TRIMASEL_TEST_SENDINPUT=1"]
fn appends_each_recovery_commit_once() {
    let window = focused_edit();
    let mut emitter = Win32SendInputEmitter::new();
    let mut expected = String::new();
    // Seed the field, then replay six separate commits before pumping messages.
    for (i, word) in ["文😀𠮷", "暑い", "暑い", "暑い", "暑い", "暑い", "熱い"]
        .into_iter()
        .enumerate()
    {
        window.check_target(i);
        emitter.emit_text(word).unwrap();
        expected.push_str(word);
        let caret = expected.encode_utf16().count() as u32;
        assert_eq!(window_text(window.hwnd), expected, "step {i}");
        assert_eq!(selection(window.hwnd), (caret, caret), "step {i}: caret");
    }
}
