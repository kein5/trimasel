//! Live Generic-mode check on Windows: `Win32SendInputEmitter` types into a
//! multi-line Win32 edit window owned by this test, and the test reads the
//! window text back after each step.
//!
//! The test injects real keyboard input, so it runs only when
//! `TRIMASEL_TEST_SENDINPUT=1` is set and prints `SKIPPED` otherwise. Run it
//! in a desktop session and leave the keyboard and mouse alone for the few
//! seconds it takes:
//!
//! ```bat
//! set TRIMASEL_TEST_SENDINPUT=1
//! cargo test -p trimasel-platform --test send_input_live -- --nocapture
//! ```
//!
//! If Windows does not bring the test window to the foreground (foreground
//! lock), the test prints `SKIPPED` without typing anything. The window has
//! no Windows IME context, so the result shows what the emitter sends, not
//! how an IME treats it.

#![cfg(windows)]

use std::time::{Duration, Instant};

use trimasel_platform::windows::Win32SendInputEmitter;
use trimasel_platform::{ControlKey, TextEmitter};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows_sys::Win32::UI::Input::Ime::{HIMC, ImmAssociateContext};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, CreateWindowExW, DestroyWindow, DispatchMessageW, ES_AUTOVSCROLL, ES_MULTILINE,
    GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW, MSG, PM_REMOVE, PeekMessageW,
    SW_SHOW, SetForegroundWindow, ShowWindow, TranslateMessage, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

/// One action and the full window text expected after it.
enum Step {
    Text(&'static str),
    Key(ControlKey),
}

const STEPS: &[(Step, &str)] = &[
    (Step::Text("ac"), "ac"),
    (Step::Key(ControlKey::Left), "ac"),
    (Step::Text("b"), "abc"),
    (Step::Key(ControlKey::Home), "abc"),
    (Step::Text("かな漢字"), "かな漢字abc"),
    (Step::Key(ControlKey::End), "かな漢字abc"),
    (Step::Key(ControlKey::Backspace), "かな漢字ab"),
    (Step::Key(ControlKey::Home), "かな漢字ab"),
    (Step::Key(ControlKey::Delete), "な漢字ab"),
    (Step::Key(ControlKey::End), "な漢字ab"),
    (Step::Text(" 😀𠮷"), "な漢字ab 😀𠮷"),
    (Step::Key(ControlKey::Enter), "な漢字ab 😀𠮷\r\n"),
    (Step::Key(ControlKey::Tab), "な漢字ab 😀𠮷\r\n\t"),
    (Step::Text("x"), "な漢字ab 😀𠮷\r\n\tx"),
    (Step::Key(ControlKey::Left), "な漢字ab 😀𠮷\r\n\tx"),
    (Step::Key(ControlKey::Right), "な漢字ab 😀𠮷\r\n\tx"),
    (Step::Text("!"), "な漢字ab 😀𠮷\r\n\tx!"),
];

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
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
fn pump(limit: Duration, done: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        // SAFETY: MSG is plain data; PeekMessageW fills it before use.
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        // SAFETY: `msg` is writable; a null window reads every message of
        // this thread.
        while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            // SAFETY: `msg` was filled by PeekMessageW.
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if done() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn window_text(hwnd: HWND) -> String {
    // SAFETY: `hwnd` is a live window of this thread.
    let len = unsafe { GetWindowTextLengthW(hwnd) }.max(0) as usize;
    let mut buf = vec![0u16; len + 1];
    // SAFETY: `buf` has room for `buf.len()` UTF-16 units.
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..n])
}

#[test]
fn types_text_and_editing_keys_into_the_focused_window() {
    if std::env::var_os("TRIMASEL_TEST_SENDINPUT").is_none_or(|v| v != "1") {
        eprintln!("SKIPPED: set TRIMASEL_TEST_SENDINPUT=1 to inject real keyboard input");
        return;
    }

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
    // SAFETY: plain query.
    let is_foreground = || unsafe { GetForegroundWindow() } == window.hwnd;
    if !pump(Duration::from_millis(500), is_foreground) {
        eprintln!("SKIPPED: Windows did not bring the test window to the foreground");
        return;
    }

    // SAFETY: plain query.
    let clipboard_before = unsafe { GetClipboardSequenceNumber() };
    let mut emitter = Win32SendInputEmitter::new();
    for (i, (step, expected)) in STEPS.iter().enumerate() {
        assert!(
            is_foreground(),
            "step {i}: focus moved away; leave the keyboard and mouse alone during the test"
        );
        match step {
            Step::Text(t) => emitter.emit_text(t),
            Step::Key(k) => emitter.emit_control(*k),
        }
        .unwrap_or_else(|e| panic!("step {i}: {e}"));
        pump(Duration::from_secs(2), || {
            window_text(window.hwnd) == *expected
        });
        assert_eq!(window_text(window.hwnd), *expected, "step {i}");
    }

    assert!(is_foreground(), "the emitter must not move focus");
    // SAFETY: plain query.
    let clipboard_after = unsafe { GetClipboardSequenceNumber() };
    assert_eq!(
        clipboard_before, clipboard_after,
        "the clipboard changed while typing (D7)"
    );
}
