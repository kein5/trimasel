//! Opt-in desktop test. Never type in a pre-existing window.
#![cfg(windows)]

mod common;
#[path = "../../trimasel-platform/tests/common/edit.rs"]
mod edit;

use common::{FakeEngine, Rig};
use trimasel_overlay::{EmitterSink, EngineHost, KeyboardController, Settings};
use trimasel_platform::TextEmitter;
use trimasel_platform::windows::Win32SendInputEmitter;
use trimasel_ui::Target::{MenuItem, OpenPhrases, PanelButton};
use trimasel_vr::Hand::{Left, Right};

#[test]
#[ignore = "types into isolated Windows EDIT controls; requires TRIMASEL_TEST_SENDINPUT=1"]
fn a_focus_change_cancels_the_press_before_insertion() {
    let text = "灯台で待ち合わせ🌅 𠮷";
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("phrases-live-{}.txt", std::process::id()));
    std::fs::write(&path, format!("{text}\r\n")).unwrap();
    let (engine, calls) = FakeEngine::new();
    let mut controller = KeyboardController::new(
        EngineHost::ready(Box::new(engine)),
        Box::new(EmitterSink::new(Win32SendInputEmitter::new())),
    );
    controller.set_phrase_file(path.clone());
    let mut rig = Rig::with_controller(
        Settings::default(),
        None,
        controller,
        Default::default(),
        calls,
    );

    let first = edit::focused_edit();
    let mut emitter = Win32SendInputEmitter::new();
    let initial_focus = emitter.focus_token().unwrap();
    rig.click(Right, OpenPhrases);
    rig.click(Left, MenuItem(0));
    assert_eq!(
        rig.app.shown_view().unwrap().panel.as_ref().unwrap().lines,
        [text]
    );
    rig.aim(Left, PanelButton(0));
    rig.trigger(Left, 1.0);
    let second = edit::focused_edit();
    second.check_target(0);
    assert_eq!(emitter.emit_text_at(initial_focus, text), None);
    rig.trigger(Left, 0.0);
    assert!(rig.app.shown_view().unwrap().panel.is_none());
    assert!(rig.app.controller().undelivered().is_empty());
    assert_eq!(edit::window_text(first.hwnd), "");
    assert_eq!(edit::window_text(second.hwnd), "");

    for confirm in [false, true] {
        rig.click(Left, OpenPhrases);
        rig.click(Right, MenuItem(0));
        second.check_target(1);
        rig.click(Right, PanelButton(if confirm { 0 } else { 2 }));
        second.check_target(2);
        let expected = if confirm { text } else { "" };
        assert_eq!(edit::window_text(first.hwnd), "");
        assert_eq!(edit::window_text(second.hwnd), expected);
        let end = expected.encode_utf16().count() as u32;
        assert_eq!(edit::selection(second.hwnd), (end, end));
    }
    // A destination change cancels even when the old field was too short.
    switch_during_capacity_check(&mut rig, &second, &first, text, 0);
    switch_during_capacity_check(&mut rig, &first, &second, text, 1);
    std::fs::remove_file(path).unwrap();
}

// Switch after the EDIT has filled both offsets but before the sender gets
// the reply. Both windows belong to this thread and outlive the callback.
fn switch_during_capacity_check(
    rig: &mut Rig,
    from: &edit::TestWindow,
    to: &edit::TestWindow,
    text: &str,
    short_by: usize,
) {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Controls::{
        EM_GETLIMITTEXT, EM_GETSEL, EM_SETLIMITTEXT, EM_SETSEL,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, SendMessageW, SetForegroundWindow, WM_SETTEXT,
    };

    static CHECKING: AtomicBool = AtomicBool::new(false);
    unsafe extern "system" fn switch(
        hwnd: HWND,
        msg: u32,
        w: usize,
        l: isize,
        _: usize,
        other: usize,
    ) -> isize {
        // SAFETY: forward unmodified parameters on the EDIT's owner thread.
        let result = unsafe { DefSubclassProc(hwnd, msg, w, l) };
        if msg == EM_GETLIMITTEXT {
            CHECKING.store(true, Relaxed);
        } else if msg == EM_GETSEL && CHECKING.swap(false, Relaxed) {
            // SAFETY: other is the second live test EDIT. Do not take focus
            // back from an unrelated window if the desktop became active.
            unsafe {
                if GetForegroundWindow() == hwnd && SetForegroundWindow(other as HWND) != 0 {
                    SetFocus(other as HWND);
                }
            }
        }
        result
    }

    let units = text.encode_utf16().count();
    let limit = units + 2 - short_by;
    from.check_target(3);
    // SAFETY: both EDITs are owned by this thread. Each string is copied
    // synchronously. The selection spans the emoji in the original field.
    unsafe {
        for (window, value, max) in [(from, "a😀b", limit), (to, "", units)] {
            SendMessageW(window.hwnd, EM_SETLIMITTEXT, max, 0);
            assert_eq!(
                SendMessageW(window.hwnd, EM_GETLIMITTEXT, 0, 0),
                max as isize
            );
            let wide = edit::wide(value);
            assert_ne!(
                SendMessageW(window.hwnd, WM_SETTEXT, 0, wide.as_ptr() as isize),
                0
            );
        }
        SendMessageW(from.hwnd, EM_SETSEL, 1, 3);
    }
    assert_eq!(edit::selection(from.hwnd), (1, 3));
    rig.click(Left, OpenPhrases);
    rig.click(Right, MenuItem(0));
    rig.aim(Left, PanelButton(0));
    rig.trigger(Left, 1.0);
    from.check_target(4);
    CHECKING.store(false, Relaxed);
    // SAFETY: install and remove on the owner thread while both EDITs live.
    unsafe {
        assert_ne!(
            SetWindowSubclass(from.hwnd, Some(switch), 1, to.hwnd as usize),
            0
        );
    }
    rig.trigger(Left, 0.0);
    // SAFETY: remove the matching callback before inspecting either field.
    unsafe {
        assert_ne!(RemoveWindowSubclass(from.hwnd, Some(switch), 1), 0);
    }
    to.check_target(5);
    assert!(rig.app.shown_view().unwrap().panel.is_none());
    assert!(rig.app.controller().undelivered().is_empty());
    assert_eq!(edit::window_text(from.hwnd), "a😀b");
    assert_eq!(edit::selection(from.hwnd), (1, 3));
    assert_eq!(edit::window_text(to.hwnd), "");

    rig.click(Left, OpenPhrases);
    rig.click(Right, MenuItem(0));
    rig.click(Right, PanelButton(0));
    to.check_target(6);
    assert_eq!(edit::window_text(from.hwnd), "a😀b");
    assert_eq!(edit::window_text(to.hwnd), text);
    assert!(rig.app.controller().undelivered().is_empty());
}
