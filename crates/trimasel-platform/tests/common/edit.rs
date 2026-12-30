use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{GetLastError, HWND, SetLastError};
use windows_sys::Win32::UI::Controls::EM_GETSEL;
use windows_sys::Win32::UI::Input::Ime::{
    HIMC, ImmAssociateContext, ImmGetContext, ImmReleaseContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, CreateWindowExW, DestroyWindow, DispatchMessageW, ES_AUTOVSCROLL, ES_MULTILINE,
    GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW, MSG, PM_REMOVE, PeekMessageW,
    SW_SHOW, SendMessageW, SetForegroundWindow, ShowWindow, TranslateMessage, WS_OVERLAPPEDWINDOW,
    WS_VISIBLE,
};

pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub(super) fn owns_input(target: HWND, foreground: HWND, focus: HWND) -> bool {
    !target.is_null() && foreground == target && focus == target
}

pub(super) fn ime_detached(context: HIMC, release: impl FnOnce(HIMC)) -> bool {
    if context.is_null() {
        return true;
    }
    release(context);
    false
}

/// The test window; restores its IME context and destroys it on drop.
pub(super) struct TestWindow {
    pub(super) hwnd: HWND,
    pub(super) old_ime: HIMC,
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
pub(super) fn pump(limit: Duration, guard: impl Fn(), done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    pump_until(
        || Instant::now() >= deadline,
        guard,
        || dispatch_one().is_some(),
        done,
    )
}

pub(super) fn dispatch_one() -> Option<MSG> {
    dispatch_with(|_| false)
}

pub(super) fn dispatch_with(handled: impl FnOnce(&mut MSG) -> bool) -> Option<MSG> {
    // SAFETY: MSG is plain data; PeekMessageW fills it before use.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    // SAFETY: msg is writable. A null window reads this thread's messages.
    if unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } == 0 {
        return None;
    }
    if handled(&mut msg) {
        return Some(msg);
    }
    // SAFETY: PeekMessageW supplied the message.
    unsafe {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    Some(msg)
}

pub(super) fn pump_until(
    expired: impl Fn() -> bool,
    guard: impl Fn(),
    mut dispatch: impl FnMut() -> bool,
    mut done: impl FnMut() -> bool,
) -> bool {
    // Keep checking the deadline even when the queue never empties.
    while !expired() {
        // A later message may restore focus before the queue drains.
        guard();
        if dispatch() {
            continue;
        }
        if done() {
            return !expired();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

// Both text queries return zero for an empty field and on failure.
fn text_count(query: impl FnOnce() -> i32) -> i32 {
    // SAFETY: the error code belongs to the calling thread.
    unsafe { SetLastError(0) };
    let count = query();
    if count == 0 {
        // SAFETY: no other Windows call has run since the query.
        let error = unsafe { GetLastError() };
        assert_eq!(error, 0, "could not read the test window text");
    }
    assert!(count >= 0, "negative test window text length");
    count
}

pub(super) fn read_text(
    length: impl FnOnce() -> i32,
    copy: impl FnOnce(&mut [u16]) -> i32,
) -> String {
    let capacity = text_count(length)
        .checked_add(1)
        .expect("test window text too long");
    let mut buf = vec![0u16; capacity as usize];
    let n = text_count(|| copy(&mut buf)) as usize;
    String::from_utf16(&buf[..n]).expect("invalid UTF-16 in the test window")
}

pub(super) fn window_text(hwnd: HWND) -> String {
    read_text(
        // SAFETY: `hwnd` is a live window of this thread.
        || unsafe { GetWindowTextLengthW(hwnd) },
        // SAFETY: the buffer includes room for the terminator.
        |buf| unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) },
    )
}

// A packed return value of zero can also mean a caret at the start.
// Require the control to supply both offsets before comparing them.
pub(super) fn read_selection(query: impl FnOnce(&mut u32, &mut u32)) -> Option<(u32, u32)> {
    let (mut start, mut end) = (u32::MAX, u32::MAX);
    query(&mut start, &mut end);
    (start != u32::MAX && end != u32::MAX).then_some((start, end))
}

pub(super) fn selection(hwnd: HWND) -> (u32, u32) {
    read_selection(|start, end| {
        // SAFETY: the EDIT control belongs to this thread. Both writable
        // DWORDs remain live until the synchronous call returns.
        unsafe {
            SendMessageW(
                hwnd,
                EM_GETSEL,
                std::ptr::from_mut(start) as usize,
                std::ptr::from_mut(end) as isize,
            );
        }
    })
    .expect("the test window did not return both selection offsets")
}

impl TestWindow {
    pub(super) fn has_input(&self) -> bool {
        // SAFETY: both queries run on the thread that owns the EDIT window.
        unsafe { owns_input(self.hwnd, GetForegroundWindow(), GetFocus()) }
    }

    pub(super) fn check_target(&self, i: usize) {
        assert!(
            self.has_input(),
            "step {i}: focus moved away; leave the keyboard and mouse alone during the test"
        );
        self.check_ime(i);
    }

    pub(super) fn check_ime(&self, i: usize) {
        // SAFETY: the EDIT belongs to this thread. Return any context
        // obtained from it to the same window before failing the check.
        let detached = unsafe {
            ime_detached(ImmGetContext(self.hwnd), |ctx| {
                ImmReleaseContext(self.hwnd, ctx);
            })
        };
        assert!(detached, "step {i}: the test window has an IME context");
    }
}

pub(super) fn focused_edit() -> TestWindow {
    assert!(
        std::env::var_os("TRIMASEL_TEST_SENDINPUT").is_some_and(|v| v == "1"),
        "set TRIMASEL_TEST_SENDINPUT=1 to inject real keyboard input"
    );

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
    assert!(
        pump(Duration::from_millis(500), || {}, || window.has_input()),
        "test window did not acquire foreground and keyboard focus; no input sent"
    );
    window
}
