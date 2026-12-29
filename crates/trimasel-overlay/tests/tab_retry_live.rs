//! Opt-in desktop test. Only the VR controllers and conversion engine are simulated.
#![cfg(windows)]

#[path = "../../trimasel-platform/tests/common/child.rs"]
mod child;
mod common;
#[path = "../../trimasel-platform/tests/common/edit.rs"]
mod edit;

use std::sync::mpsc;
use std::time::{Duration, Instant};

use common::{FakeEngine, Rig};
use edit::{dispatch_with, focused_edit, pump_until, selection, wide, window_text};
use trimasel_conversion::{ConversionEngine, Key, SessionHandle};
use trimasel_overlay::{EmitterSink, EngineHost, KeyboardController, Settings};
use trimasel_platform::windows::Win32SendInputEmitter;
use trimasel_ui::{KeyKind, Target};
use trimasel_vr::Hand;
use windows_sys::Win32::UI::Controls::EM_SETSEL;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsDialogMessageW, SendMessageW, WM_SETTEXT,
};

#[test]
#[ignore = "injects real keyboard input on Windows; requires TRIMASEL_TEST_SENDINPUT=1"]
fn retry_and_discard_after_tab_keep_the_next_commit_separate() {
    // Run serially so the cases never compete for foreground focus.
    let window = focused_edit();
    for retry_hand in [None, Some(Hand::Left), Some(Hand::Right)] {
        check_notice(&window, retry_hand, Target::PanelButton(0), "c日😀d", 4);
        check_notice(&window, retry_hand, Target::PanelButton(1), "cd", 1);
    }
}

fn check_notice(
    window: &edit::TestWindow,
    retry_hand: Option<Hand>,
    button: Target,
    expected: &str,
    caret: u32,
) {
    let first = window.child("EDIT");
    let second = window.child("EDIT");
    window.check_target(1);
    // SAFETY: this thread owns both fields and the text is copied synchronously.
    unsafe {
        SendMessageW(second.hwnd, WM_SETTEXT, 0, wide("cd").as_ptr() as isize);
        SetFocus(first.hwnd);
    }
    first.check_ime(1);
    second.check_ime(2);
    // SAFETY: query focus on the thread that owns the fields.
    let focus = || unsafe {
        assert_eq!(GetForegroundWindow(), window.hwnd);
        let hwnd = GetFocus();
        assert!(hwnd == first.hwnd || hwnd == second.hwnd);
        hwnd
    };
    assert_eq!(focus(), first.hwnd);
    let target = window.hwnd as usize;
    std::thread::scope(|scope| {
        let (paused, notice) = mpsc::channel();
        let (resume, ready) = mpsc::channel();
        let limit = Duration::from_secs(10);
        let worker = scope.spawn(move || {
            let (mut engine, calls) = FakeEngine::new();
            for ch in "ab\t日😀".chars() {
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
            assert_eq!(rig.app.controller().undelivered(), "日😀");
            assert!(rig.app.shown_view().unwrap().panel.is_some());
            paused.send(()).unwrap();
            ready.recv_timeout(limit).unwrap();
            check();
            if let Some(retry) = retry_hand {
                let panel = rig.app.shown_view().unwrap().panel.clone().unwrap();
                let discard = retry.other();
                rig.aim(retry, Target::PanelButton(0));
                rig.trigger(retry, 1.0);
                rig.aim(discard, Target::PanelButton(1));
                rig.trigger(discard, 1.0);
                // Release both in one frame with the second EDIT ready to accept text.
                rig.backend().set_trigger(retry, 0.0);
                rig.trigger(discard, 0.0);
                rig.tick();
                assert_eq!(rig.app.controller().undelivered(), "日😀");
                assert_eq!(rig.app.shown_view().unwrap().panel.as_ref(), Some(&panel));
                paused.send(()).unwrap();
                ready.recv_timeout(limit).unwrap();
                check();
            }
            rig.click(Hand::Left, button);
            assert!(rig.app.controller().undelivered().is_empty());
            assert!(rig.app.shown_view().unwrap().panel.is_none());

            paused.send(()).unwrap();
            ready.recv_timeout(limit).unwrap();
            check();
            rig.click(Hand::Right, rig.key('z'));
            check();
            rig.click(Hand::Right, rig.kind(KeyKind::Enter));
            assert!(rig.app.controller().undelivered().is_empty());
            assert!(rig.app.shown_view().unwrap().panel.is_none());
        });

        // Keep dispatching messages while the sender waits for the effect of Tab.
        let pump = |done: &dyn Fn() -> bool| {
            let deadline = Instant::now() + limit;
            assert!(pump_until(
                || Instant::now() >= deadline,
                || {
                    focus();
                },
                || dispatch_with(|msg| {
                    // SAFETY: the test owns the window and dequeued message.
                    unsafe { IsDialogMessageW(window.hwnd, msg) != 0 }
                })
                .is_some(),
                done,
            ));
        };
        pump(&|| worker.is_finished() || (focus() == second.hwnd && notice.try_recv().is_ok()));
        assert_eq!(focus(), second.hwnd);
        assert_eq!(window_text(first.hwnd), "ab");
        assert_eq!(window_text(second.hwnd), "cd");
        // SAFETY: put the caret between c and d in our second EDIT.
        unsafe { SendMessageW(second.hwnd, EM_SETSEL, 1, 1) };
        assert_eq!(selection(second.hwnd), (1, 1));
        assert_eq!(focus(), second.hwnd);
        resume.send(()).unwrap();
        pump(&|| worker.is_finished() || notice.try_recv().is_ok());
        assert_eq!(focus(), second.hwnd);
        assert_eq!(window_text(first.hwnd), "ab");
        if retry_hand.is_some() {
            assert_eq!(window_text(second.hwnd), "cd");
            assert_eq!(selection(second.hwnd), (1, 1));
            resume.send(()).unwrap();
            pump(&|| worker.is_finished() || notice.try_recv().is_ok());
            assert_eq!(focus(), second.hwnd);
            assert_eq!(window_text(first.hwnd), "ab");
        }
        assert_eq!(window_text(second.hwnd), expected);
        assert_eq!(selection(second.hwnd), (caret, caret));
        resume.send(()).unwrap();
        pump(&|| worker.is_finished());
        worker.join().unwrap();
    });
    assert_eq!(focus(), second.hwnd);
    assert_eq!(window_text(first.hwnd), "ab");
    let mut after = expected.to_owned();
    after.insert(after.len() - 1, 'z');
    assert_eq!(window_text(second.hwnd), after);
    assert_eq!(selection(second.hwnd), (caret + 1, caret + 1));
    // SAFETY: restore the parent before dropping the two child windows.
    unsafe { SetFocus(window.hwnd) };
    window.check_target(3);
}
