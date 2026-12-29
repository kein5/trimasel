//! Opt-in Unicode delivery check for a non-edit control. Run separately
//! from send_input_live on an idle desktop. This does not verify D7.
#![cfg(windows)]

#[path = "common/child.rs"]
mod child;
#[path = "common/edit.rs"]
mod edit;
#[path = "common/fallback.rs"]
mod fallback;

use std::time::{Duration, Instant};
use trimasel_platform::windows::Win32SendInputEmitter;
use trimasel_platform::{ControlKey, TextEmitter};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, WM_CHAR};

#[test]
#[ignore = "injects real keyboard input on Windows; requires TRIMASEL_TEST_SENDINPUT=1"]
fn delivers_a_mixed_burst_to_the_focused_non_edit_control() {
    let window = edit::focused_edit();
    let mut emitter = Win32SendInputEmitter::new();
    let burst = "a😀𠮷日本語".repeat(64);
    fallback::check_fallback(&window, &mut emitter, &burst);
    assert_eq!(edit::window_text(window.hwnd), "");
    assert_eq!(edit::selection(window.hwnd), (0, 0));

    // Keep both scenarios on one thread so they never compete for focus.
    check_pending_edit(&window, &mut emitter);
}

fn check_pending_edit(window: &edit::TestWindow, emitter: &mut Win32SendInputEmitter) {
    let other = window.child("STATIC");
    window.check_target(2);
    emitter.emit_text("ab").unwrap();
    assert_eq!(edit::selection(window.hwnd), (2, 2));
    window.check_target(3);
    emitter.emit_control(ControlKey::Left).unwrap();
    assert!(edit::pump(
        Duration::from_secs(2),
        || window.check_target(4),
        || edit::selection(window.hwnd) == (1, 1)
    ));

    // Move focus after Left takes effect but before the emitter confirms it.
    window.check_target(5);
    // SAFETY: both windows belong to this thread.
    unsafe { SetFocus(other.hwnd) };
    let check_child = || {
        // SAFETY: these queries run on the thread that owns both windows.
        unsafe {
            assert_eq!(GetForegroundWindow(), window.hwnd);
            assert_eq!(GetFocus(), other.hwnd);
        }
        other.check_ime(6);
    };
    check_child();
    let suffix = "X😀";
    assert!(emitter.emit_text(suffix).unwrap_err().nothing_delivered());

    // An error alone cannot rule out queued Unicode input.
    let start = Instant::now();
    assert!(edit::pump_until(
        || start.elapsed() >= Duration::from_secs(2),
        check_child,
        || {
            let Some(msg) = edit::dispatch_one() else {
                return false;
            };
            assert_ne!(msg.message, WM_CHAR, "unexpected text after focus switch");
            true
        },
        || start.elapsed() >= Duration::from_millis(100)
    ));
    assert_eq!(edit::window_text(window.hwnd), "ab");
    assert_eq!(edit::selection(window.hwnd), (1, 1));
    check_child();
    // SAFETY: restore focus to the parent on the same thread.
    unsafe { SetFocus(window.hwnd) };
    window.check_target(7);
    emitter.emit_text(suffix).unwrap();
    window.check_target(8);
    assert_eq!(edit::window_text(window.hwnd), "aX😀b");
    assert_eq!(edit::selection(window.hwnd), (4, 4));
}
