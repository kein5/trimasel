//! Opt-in desktop test with simulated controllers and a private EDIT.
#![cfg(windows)]

mod common;
#[path = "../../trimasel-platform/tests/common/edit.rs"]
mod edit;

use common::{FakeEngine, Rig};
use trimasel_overlay::{EmitterSink, EngineHost, KeyboardController, Settings};
use trimasel_platform::windows::Win32SendInputEmitter;
use trimasel_ui::{KeyKind, Layer, Target, layout::PALETTE};
use trimasel_vr::Hand;

#[test]
#[ignore = "types into a Windows EDIT; requires TRIMASEL_TEST_SENDINPUT=1"]
fn palette_inserts_each_label_once_without_moving_focus() {
    let (engine, calls) = FakeEngine::new();
    let controller = KeyboardController::new(
        EngineHost::ready(Box::new(engine)),
        Box::new(EmitterSink::new(Win32SendInputEmitter::new())),
    );
    let mut rig = Rig::with_controller(
        Settings::default(),
        None,
        controller,
        Default::default(),
        calls,
    );
    let window = edit::focused_edit();
    rig.click(Hand::Right, rig.kind(KeyKind::Symbols));
    rig.click(Hand::Left, Target::OpenPalette);
    let mut expected = String::new();
    for (i, label) in PALETTE.iter().enumerate() {
        window.check_target(i);
        rig.click(Hand::ALL[i % 2], Target::PaletteCell(i));
        window.check_target(i);
        expected.push_str(label);
        assert_eq!(edit::window_text(window.hwnd), expected);
        let caret = expected.encode_utf16().count() as u32;
        assert_eq!(edit::selection(window.hwnd), (caret, caret));
    }
    rig.click(Hand::Right, Target::PaletteCell(PALETTE.len()));
    assert_eq!(rig.app.shown_view().unwrap().layer, Layer::Letters);
    window.check_target(PALETTE.len());
    assert_eq!(edit::window_text(window.hwnd), expected);
}
