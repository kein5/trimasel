//! Opt-in Unicode delivery check for a non-edit control. Run separately
//! from send_input_live on an idle desktop. This does not verify D7.
#![cfg(windows)]

#[path = "common/child.rs"]
mod child;
#[path = "common/edit.rs"]
mod edit;
#[path = "common/fallback.rs"]
mod fallback;

use trimasel_platform::windows::Win32SendInputEmitter;

#[test]
#[ignore = "injects real keyboard input on Windows; requires TRIMASEL_TEST_SENDINPUT=1"]
fn delivers_a_mixed_burst_to_the_focused_non_edit_control() {
    let window = edit::focused_edit();
    let mut emitter = Win32SendInputEmitter::new();
    let burst = "a😀𠮷日本語".repeat(64);
    fallback::check_fallback(&window, &mut emitter, &burst);
    assert_eq!(edit::window_text(window.hwnd), "");
    assert_eq!(edit::selection(window.hwnd), (0, 0));
}
