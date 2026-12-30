//! Opt-in desktop test. The conversion engine and VR controllers are simulated.
#![cfg(windows)]

mod common;
#[path = "../../trimasel-platform/tests/common/edit.rs"]
mod edit;

use std::{sync::mpsc, time::Duration};

use common::{FakeEngine, Rig};
use edit::{focused_edit, pump, selection, wide, window_text};
use trimasel_conversion::{ConversionEngine, Key, SessionHandle};
use trimasel_overlay::{EmitterSink, EngineHost, KeyboardController, Settings};
use trimasel_platform::windows::Win32SendInputEmitter;
use trimasel_ui::{KeyKind, Target};
use trimasel_vr::Hand;
use windows_sys::Win32::UI::Controls::{EM_SETLIMITTEXT, EM_SETSEL};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SendMessageW, WM_SETTEXT};

#[test]
#[ignore = "injects real keyboard input on Windows; requires TRIMASEL_TEST_SENDINPUT=1"]
fn making_room_and_retrying_preserves_the_prefix_and_does_not_repeat_keys() {
    let window = focused_edit();
    let target = window.hwnd as usize;
    let wait = Duration::from_secs(10);
    let word = "文𠮷";
    for prefix in ["", "ab\r\n", "ab\t"] {
        // The leading x leaves the field one UTF-16 unit short.
        let expected = format!("{prefix}{word}");
        let limit = expected.encode_utf16().count();
        let seed = |text: &str| {
            window.check_target(0);
            let end = text.encode_utf16().count();
            // SAFETY: this thread owns the EDIT and the text is copied synchronously.
            unsafe {
                SendMessageW(window.hwnd, EM_SETLIMITTEXT, limit, 0);
                SendMessageW(window.hwnd, WM_SETTEXT, 0, wide(text).as_ptr() as isize);
                SendMessageW(window.hwnd, EM_SETSEL, end, end as isize);
            }
            assert_eq!(window_text(window.hwnd), text);
            assert_eq!(selection(window.hwnd), (end as u32, end as u32));
        };
        seed("x");
        std::thread::scope(|scope| {
            let (paused, notice) = mpsc::channel();
            let (resume, ready) = mpsc::channel();
            let worker = scope.spawn(move || {
                let (mut engine, calls) = FakeEngine::new();
                for ch in prefix.chars().chain(word.chars()) {
                    engine
                        .send_key(SessionHandle(1), Key::Char(ch).into())
                        .unwrap();
                }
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
                // SAFETY: the query returns only the foreground window handle.
                let check = || assert_eq!(unsafe { GetForegroundWindow() } as usize, target);
                check();
                rig.click(Hand::Right, rig.kind(KeyKind::Enter));
                assert_eq!(rig.app.controller().undelivered(), word);
                assert!(rig.app.shown_view().unwrap().panel.is_some());
                paused.send(()).unwrap();
                ready.recv_timeout(wait).unwrap();
                check();
                rig.click(Hand::Left, Target::PanelButton(0));
                assert!(rig.app.controller().undelivered().is_empty());
                assert!(rig.app.shown_view().unwrap().panel.is_none());
            });
            // Dispatch real Enter and Tab messages while the emitter waits.
            let guard = || window.check_target(1);
            assert!(pump(wait, guard, || worker.is_finished()
                || notice.try_recv().is_ok()));
            assert_eq!(window_text(window.hwnd), format!("x{prefix}"));
            seed(prefix);
            resume.send(()).unwrap();
            assert!(pump(wait, guard, || worker.is_finished()));
            worker.join().unwrap();
        });
        window.check_target(2);
        assert_eq!(window_text(window.hwnd), expected);
        assert_eq!(selection(window.hwnd), (limit as u32, limit as u32));
    }
}
