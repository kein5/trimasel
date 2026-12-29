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
    std::fs::remove_file(path).unwrap();
}
