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
    for case in [
        Case::Single,
        Case::Conflict(Hand::Left),
        Case::Conflict(Hand::Right),
    ] {
        check_notice(&window, case, Target::PanelButton(0), "c日😀d", 4);
        check_notice(&window, case, Target::PanelButton(1), "cd", 1);
    }
    check_notice(
        &window,
        Case::SecondTab,
        Target::PanelButton(0),
        "c😀𠮷d",
        5,
    );
}

#[derive(Clone, Copy)]
enum Case {
    Single,
    Conflict(Hand),
    SecondTab,
}

fn check_notice(window: &edit::TestWindow, case: Case, button: Target, expected: &str, caret: u32) {
    let first = window.child("EDIT");
    let middle = matches!(case, Case::SecondTab).then(|| window.child("EDIT"));
    let last = window.child("EDIT");
    let next = middle.as_ref().unwrap_or(&last);
    window.check_target(1);
    // SAFETY: this thread owns both fields and the text is copied synchronously.
    unsafe {
        SendMessageW(last.hwnd, WM_SETTEXT, 0, wide("cd").as_ptr() as isize);
        SetFocus(first.hwnd);
    }
    first.check_ime(1);
    next.check_ime(2);
    if middle.is_some() {
        last.check_ime(3);
    }
    // SAFETY: query focus on the thread that owns the fields.
    let focus = || unsafe {
        assert_eq!(GetForegroundWindow(), window.hwnd);
        let hwnd = GetFocus();
        assert!(hwnd == first.hwnd || hwnd == next.hwnd || hwnd == last.hwnd);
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
            let suffix = if matches!(case, Case::SecondTab) {
                "日\t😀𠮷"
            } else {
                "日😀"
            };
            for ch in "ab\t".chars().chain(suffix.chars()) {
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
            assert_eq!(rig.app.controller().undelivered(), suffix);
            assert!(rig.app.shown_view().unwrap().panel.is_some());
            paused.send(()).unwrap();
            ready.recv_timeout(limit).unwrap();
            check();
            if matches!(case, Case::SecondTab) {
                // Hold Discard across the retry that creates a new notice.
                rig.aim(Hand::Left, Target::PanelButton(1));
                rig.trigger(Hand::Left, 1.0);
                rig.click(Hand::Right, Target::PanelButton(0));
                rig.trigger(Hand::Left, 0.0);
                assert_eq!(rig.app.controller().undelivered(), "😀𠮷");
                assert!(rig.app.shown_view().unwrap().panel.is_some());
                paused.send(()).unwrap();
                ready.recv_timeout(limit).unwrap();
                check();
            }
            if let Case::Conflict(retry) = case {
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
                assert_eq!(rig.app.controller().undelivered(), suffix);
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
        pump(&|| worker.is_finished() || (focus() == next.hwnd && notice.try_recv().is_ok()));
        assert_eq!(focus(), next.hwnd);
        if let Some(field) = &middle {
            assert_eq!(window_text(first.hwnd), "ab");
            assert_eq!(window_text(field.hwnd), "");
            assert_eq!(window_text(last.hwnd), "cd");
            resume.send(()).unwrap();
            pump(&|| worker.is_finished() || (focus() == last.hwnd && notice.try_recv().is_ok()));
            assert_eq!(window_text(field.hwnd), "日");
        }
        assert_eq!(focus(), last.hwnd);
        assert_eq!(window_text(first.hwnd), "ab");
        assert_eq!(window_text(last.hwnd), "cd");
        // SAFETY: put the caret between c and d in the final EDIT.
        unsafe { SendMessageW(last.hwnd, EM_SETSEL, 1, 1) };
        assert_eq!(selection(last.hwnd), (1, 1));
        assert_eq!(focus(), last.hwnd);
        resume.send(()).unwrap();
        pump(&|| worker.is_finished() || notice.try_recv().is_ok());
        assert_eq!(focus(), last.hwnd);
        assert_eq!(window_text(first.hwnd), "ab");
        if matches!(case, Case::Conflict(_)) {
            assert_eq!(window_text(last.hwnd), "cd");
            assert_eq!(selection(last.hwnd), (1, 1));
            resume.send(()).unwrap();
            pump(&|| worker.is_finished() || notice.try_recv().is_ok());
            assert_eq!(focus(), last.hwnd);
            assert_eq!(window_text(first.hwnd), "ab");
        }
        assert_eq!(window_text(last.hwnd), expected);
        assert_eq!(selection(last.hwnd), (caret, caret));
        resume.send(()).unwrap();
        pump(&|| worker.is_finished());
        worker.join().unwrap();
    });
    assert_eq!(focus(), last.hwnd);
    assert_eq!(window_text(first.hwnd), "ab");
    if let Some(field) = &middle {
        assert_eq!(window_text(field.hwnd), "日");
    }
    let mut after = expected.to_owned();
    after.insert(after.len() - 1, 'z');
    assert_eq!(window_text(last.hwnd), after);
    assert_eq!(selection(last.hwnd), (caret + 1, caret + 1));
    // SAFETY: restore the parent before dropping the two child windows.
    unsafe { SetFocus(window.hwnd) };
    window.check_target(3);
}
