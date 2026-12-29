use super::edit::{TestWindow, dispatch_one};
use std::time::{Duration, Instant};
use trimasel_platform::TextEmitter;
use trimasel_platform::windows::Win32SendInputEmitter;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

pub(super) fn check_fallback(
    window: &TestWindow,
    emitter: &mut Win32SendInputEmitter,
    sample: &str,
) {
    let hwnd = window.hwnd;
    // STATIC is not an edit control. Its thread must receive the fallback
    // keystrokes as WM_CHAR, including both halves of each surrogate pair.
    let other = window.child("STATIC");
    window.check_target(0);
    // SAFETY: both handles belong to this thread.
    unsafe { SetFocus(other.hwnd) };
    // SAFETY: query focus on the thread that owns both windows.
    let check_focus = || unsafe {
        assert_eq!(GetForegroundWindow(), hwnd);
        assert_eq!(GetFocus(), other.hwnd);
    };
    other.check_ime(0);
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
    check_focus();
    // SAFETY: restore focus to the parent owned by this thread.
    unsafe { SetFocus(hwnd) };

    window.check_target(1);
}
