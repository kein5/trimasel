//! Unattended overlay tests against the headless `MockVrBackend`.
//!
//! They cover, in software, the behaviors Issue #7 lists for the SERGULATH
//! virtual-device runs: dual-hand hit-testing, press-lock hysteresis,
//! key repeat, placement modes, grip drag, recenter, draft preservation on
//! dismiss, and dashboard / standby safety. They do not replace the runs
//! against a real SteamVR runtime.

mod common;

use std::time::Duration;

use common::{EngineCall, FakeEngine, Rig};
use trimasel_conversion::{EngineAction, Key, KeyStroke};
use trimasel_overlay::{
    EngineHost, HOVER_LOCK_MAX, KeyboardController, OverlayApp, PlacementMode, RecordingSink,
    Settings, SinkEvent, TickOutcome, level_head,
};
use trimasel_ui::{EngineStatus, KeyKind, NoFonts, Renderer, Target};
use trimasel_vr::{Hand, MockVrBackend, Pose, Vec3};

#[test]
fn keyboard_appears_in_front_with_texture_and_pointer_overlays() {
    let mut rig = Rig::new();
    let kb = rig.app.keyboard_overlay();
    let o = rig.backend().overlay(kb).clone();
    assert!(o.visible);
    assert_eq!(o.texture_size, Some((1600, 800)));
    assert_eq!(o.width_m, 0.62);
    assert_eq!(o.curvature, 0.10);
    let pose = o.pose.expect("placed");
    let eye = rig.backend().frame.hmd.unwrap().position();
    let d = (pose.position() - eye).length();
    assert!((0.65..=0.85).contains(&d));
    let launcher = rig.app.launcher_overlay();
    assert!(!rig.backend().overlay(launcher).visible);

    rig.app.close().unwrap();
    rig.backend().frame.hmd = None;
    rig.tick();
    rig.app.open().unwrap();
    rig.tick();
    let recovered = Pose::from_yaw(1.2, Vec3::new(0.5, 1.6, 0.5));
    rig.backend().frame.hmd = Some(recovered);
    rig.tick();
    let reopened = rig.backend().overlay(kb).pose.unwrap();
    let local = level_head(&recovered)
        .inverse()
        .transform_point(reopened.position());
    assert!(local.z < -0.6 && local.x.abs() < 1e-3, "{local:?}");
    rig.backend().frame.hmd = Some(Pose::IDENTITY);
    rig.tick();
    assert_eq!(rig.backend().overlay(kb).pose, Some(reopened));
}

#[test]
fn both_hands_type_independently_with_haptics() {
    let mut rig = Rig::new();
    let (a, k) = (rig.key('a'), rig.key('k'));
    rig.aim(Hand::Left, a);
    rig.aim(Hand::Right, k);
    let view = rig.app.shown_view().unwrap().clone();
    assert_eq!(
        view.hover,
        [Some(a), Some(k)],
        "each hand hovers its own key"
    );
    rig.backend().haptics.clear();
    rig.trigger(Hand::Left, 1.0);
    rig.trigger(Hand::Right, 1.0);
    let view = rig.app.shown_view().unwrap().clone();
    assert_eq!(view.pressed, [Some(a), Some(k)], "both press-locked");
    rig.trigger(Hand::Right, 0.0);
    rig.trigger(Hand::Left, 0.0);
    assert_eq!(rig.typed(), "ka", "fires in release order");
    let hands: Vec<Hand> = rig.backend().haptics.iter().map(|(h, _)| *h).collect();
    assert_eq!(
        hands,
        vec![Hand::Left, Hand::Right],
        "press pulses per hand"
    );
    let pulse = rig.backend().haptics[0].1;
    assert_eq!(pulse.duration, Duration::from_micros(1500));
    // Pointer overlays sit on the keyboard surface.
    for hand in Hand::ALL {
        let p = rig.app.pointer_overlay(hand);
        assert!(rig.backend().overlay(p).visible, "{hand:?} pointer shown");
    }
}

#[test]
fn hover_enter_gives_light_pulse() {
    let mut rig = Rig::new();
    rig.backend().haptics.clear();
    let g = rig.key('g');
    rig.aim(Hand::Right, g);
    let pulses = &rig.backend().haptics;
    assert!(!pulses.is_empty());
    assert!(
        pulses
            .iter()
            .all(|(h, p)| *h == Hand::Right && p.duration == Duration::from_micros(300))
    );
}

#[test]
fn zero_amplitude_mutes_only_the_selected_pulse() {
    for (hover, press, expected_us) in [(0.0, 0.5, 1500), (0.15, 0.0, 300)] {
        let mut settings = Settings::default();
        settings.haptics.hover_amplitude = hover;
        settings.haptics.press_amplitude = press;
        let mut rig = Rig::with(settings, None, FakeEngine::new());
        rig.backend().haptics.clear();
        rig.click(Hand::Right, rig.key('g'));
        let pulses = &rig.backend().haptics;
        assert_eq!(pulses.len(), 1, "{pulses:?}");
        assert_eq!(pulses[0].1.duration, Duration::from_micros(expected_us));
    }
}

#[test]
fn losing_aim_cancels_only_that_hand_even_if_tracking_returns_before_release() {
    for lost in Hand::ALL {
        let steady = lost.other();
        let mut rig = Rig::new();
        let (a, k) = (rig.key('a'), rig.key('k'));
        rig.aim(lost, a);
        rig.aim(steady, k);
        rig.trigger(lost, 1.0);
        rig.trigger(steady, 1.0);
        let pointer = rig.app.pointer_overlay(lost);
        let other_pointer = rig.app.pointer_overlay(steady);
        assert!(rig.backend().overlay(pointer).visible);

        // A one-frame pose dropout leaves the buttons connected.
        let aim = rig.backend().frame.controllers[lost.index()]
            .aim
            .take()
            .unwrap();
        rig.tick();
        assert!(!rig.backend().overlay(pointer).visible);
        assert!(rig.backend().overlay(other_pointer).visible);
        let view = rig.app.shown_view().unwrap();
        assert_eq!(view.pressed[lost.index()], None);
        assert_eq!(view.pressed[steady.index()], Some(k));

        rig.backend().frame.controllers[lost.index()].aim = Some(aim);
        rig.tick();
        assert!(rig.backend().overlay(pointer).visible);
        rig.trigger(lost, 0.0);
        assert_eq!(rig.typed(), "");
        rig.trigger(steady, 0.0);
        assert_eq!(rig.typed(), "k");
        rig.click(lost, a);
        assert_eq!(rig.typed(), "ka");
    }
}

#[test]
fn drifting_beyond_cancel_margin_never_fires_the_neighbor() {
    let mut rig = Rig::new();
    let g = rig.key('g');
    rig.aim(Hand::Right, g);
    rig.trigger(Hand::Right, 1.0);
    let rect = rig.app.layout().target_rect(g);
    let far = rig.app.layout().point_to_uv(trimasel_ui::Point::new(
        rect.right() + rect.w * 0.6,
        rect.center().y,
    ));
    rig.aim_uv(Hand::Right, far);
    rig.trigger(Hand::Right, 0.0);
    assert_eq!(rig.typed(), "", "cancelled, neither g nor h");

    // Small tremor inside the margin still types the locked key.
    rig.aim(Hand::Right, g);
    rig.trigger(Hand::Right, 1.0);
    let near = rig.app.layout().point_to_uv(trimasel_ui::Point::new(
        rect.right() + rect.w * 0.2,
        rect.center().y,
    ));
    rig.aim_uv(Hand::Right, near);
    rig.trigger(Hand::Right, 0.0);
    assert_eq!(rig.typed(), "g");
}

#[test]
fn backspace_and_arrows_repeat_letters_do_not() {
    let mut rig = Rig::new();
    let bs = rig.kind(KeyKind::Backspace);
    rig.aim(Hand::Right, bs);
    rig.trigger(Hand::Right, 1.0);
    rig.run_ms(1000);
    rig.trigger(Hand::Right, 0.0);
    let n = rig
        .calls()
        .iter()
        .filter(|c| **c == EngineCall::Key(Key::Backspace.into()))
        .count();
    // First repeat at 400 ms, then every 70 ms: about 9 in one second.
    assert!((8..=10).contains(&n), "backspaces: {n}");
    // Backspace with no composition reaches the target field.
    assert!(
        rig.sink()
            .iter()
            .all(|e| *e == SinkEvent::Key(Key::Backspace.into()))
    );

    let left = rig.kind(KeyKind::Left);
    rig.aim(Hand::Left, left);
    rig.trigger(Hand::Left, 1.0);
    rig.run_ms(600);
    rig.trigger(Hand::Left, 0.0);
    let lefts = rig
        .calls()
        .iter()
        .filter(|c| **c == EngineCall::Key(Key::Left.into()))
        .count();
    assert!(lefts >= 3, "left arrow repeats: {lefts}");

    let q = rig.key('q');
    rig.aim(Hand::Right, q);
    rig.trigger(Hand::Right, 1.0);
    rig.run_ms(1500);
    rig.trigger(Hand::Right, 0.0);
    assert_eq!(rig.typed(), "q", "letters type once");
}

#[test]
fn cancelling_backspace_repeat_preserves_the_other_hands_press() {
    for (moving, steady) in [(Hand::Left, Hand::Right), (Hand::Right, Hand::Left)] {
        let mut rig = Rig::new();
        let delete = rig.kind(KeyKind::Backspace);
        let letter = rig.key('k');
        rig.aim(steady, letter);
        rig.aim(moving, delete);
        rig.trigger(steady, 1.0);
        rig.trigger(moving, 1.0);
        rig.run_ms(650);
        assert!(rig.sink().len() >= 2, "repeat started");

        // Cross the other pointer while both triggers are still held.
        rig.aim(moving, letter);
        let view = rig.app.shown_view().unwrap();
        assert_eq!(view.pressed[steady.index()], Some(letter));
        assert_eq!(view.pressed[moving.index()], None);
        let sent = rig.sink();
        assert!(
            sent.iter()
                .all(|e| *e == SinkEvent::Key(Key::Backspace.into()))
        );
        rig.run_ms(600);
        rig.trigger(moving, 0.0);
        assert_eq!(rig.sink(), sent);
        assert_eq!(rig.typed(), "");

        rig.trigger(steady, 0.0);
        assert_eq!(rig.typed(), "k");
        rig.click(moving, rig.key('a'));
        assert_eq!(rig.typed(), "ka");
    }
}

#[test]
fn backspace_repeat_needs_a_tracked_release_after_aim_loss() {
    for hand in Hand::ALL {
        let mut rig = Rig::new();
        let delete = rig.kind(KeyKind::Backspace);
        rig.aim(hand, delete);
        rig.trigger(hand, 1.0);
        rig.run_ms(650);
        let sent = rig.sink();
        assert!(sent.len() >= 2);

        // A zero sample without a pose is not a release.
        let aim = rig.backend().frame.controllers[hand.index()]
            .aim
            .take()
            .unwrap();
        rig.trigger(hand, 0.0);
        rig.backend().frame.controllers[hand.index()].aim = Some(aim);
        rig.trigger(hand, 1.0);
        rig.run_ms(650);
        rig.trigger(hand, 0.0);
        assert_eq!(rig.sink(), sent, "held trigger resumed deletion");

        rig.click(hand, delete);
        let mut expected = sent;
        expected.push(SinkEvent::Key(Key::Backspace.into()));
        assert_eq!(rig.sink(), expected);
    }
}

#[test]
fn stalled_frame_caps_backspace_and_discards_missed_repeats() {
    let mut rig = Rig::new();
    let bs = rig.kind(KeyKind::Backspace);
    rig.aim(Hand::Right, bs);
    rig.trigger(Hand::Right, 1.0);

    rig.now += Duration::from_secs(1);
    rig.tick();
    let delete = SinkEvent::Key(Key::Backspace.into());
    assert_eq!(rig.sink(), vec![delete.clone(); 2]);

    rig.tick();
    assert_eq!(rig.sink().len(), 2);
    rig.run_ms(70);
    assert_eq!(rig.sink(), vec![delete; 3]);
    rig.trigger(Hand::Right, 0.0);
    assert_eq!(rig.sink().len(), 3);
}

#[test]
fn a_blocked_backspace_stops_the_remaining_repeats_in_a_stalled_frame() {
    use trimasel_overlay::{DeliveryError, OutputSink};

    struct BlockFirst {
        first: bool,
        sink: RecordingSink,
    }

    impl OutputSink for BlockFirst {
        fn commit_text(&mut self, _: &str) -> Result<(), DeliveryError> {
            panic!("expected only Backspace")
        }

        fn forward_key(&mut self, key: KeyStroke) -> Result<(), DeliveryError> {
            assert_eq!(key, Key::Backspace.into());
            if std::mem::take(&mut self.first) {
                return Err(DeliveryError::Blocked {
                    undelivered: String::new(),
                });
            }
            self.sink.forward_key(key)
        }
    }

    let (engine, calls) = FakeEngine::new();
    let sink = RecordingSink::new();
    let events = sink.handle();
    let controller = KeyboardController::new(
        EngineHost::ready(Box::new(engine)),
        Box::new(BlockFirst { first: true, sink }),
    );
    let mut rig = Rig::with_controller(Settings::default(), None, controller, events, calls);
    let delete = rig.kind(KeyKind::Backspace);
    rig.aim(Hand::Right, delete);
    rig.trigger(Hand::Right, 1.0);

    // Two repeats are due in this update. Only the first would be refused.
    rig.now += Duration::from_secs(1);
    rig.tick();
    assert!(rig.app.shown_view().unwrap().panel.is_some());
    assert!(rig.sink().is_empty());

    rig.trigger(Hand::Right, 0.0);
    rig.click(Hand::Left, Target::PanelButton(0));
    rig.run_ms(100);
    assert!(rig.sink().is_empty());
    rig.click(Hand::Right, delete);
    assert_eq!(rig.sink(), [SinkEvent::Key(Key::Backspace.into())]);
}

#[test]
fn placement_button_cycles_modes_and_saves_settings() {
    let dir = std::env::temp_dir().join(format!("trimasel-overlay-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("config.json");
    let mut rig = Rig::with(Settings::default(), Some(path.clone()), FakeEngine::new());
    let kb = rig.app.keyboard_overlay();

    rig.click(Hand::Right, Target::Placement);
    assert_eq!(rig.app.placement().mode(), PlacementMode::Head);
    assert_eq!(
        Settings::load(&path).unwrap().placement.mode,
        PlacementMode::Head
    );
    // Head mode follows your heading.
    rig.backend().aim_away(Hand::Right);
    rig.backend().frame.hmd = Some(Pose::from_yaw(1.0, Vec3::new(0.0, 1.6, 0.0)));
    rig.run_ms(2000);
    let pose = rig.backend().overlay(kb).pose.unwrap();
    let hmd = rig.backend().frame.hmd.unwrap();
    let ahead = level_head(&hmd).inverse().transform_point(pose.position());
    assert!(
        ahead.z < -0.5 && ahead.x.abs() < 0.05,
        "in front after turning: {ahead:?}"
    );

    // Controller mode: compact and flat on the left controller.
    rig.backend().frame.hmd = Some(Pose::translation(Vec3::new(0.0, 1.6, 0.0)));
    rig.run_ms(2000);
    rig.click(Hand::Right, Target::Placement);
    assert_eq!(rig.app.placement().mode(), PlacementMode::Controller);
    let o = rig.backend().overlay(kb).clone();
    assert_eq!((o.width_m, o.curvature), (0.36, 0.0));
    let left = rig.backend().frame.controllers[0].aim.unwrap();
    let rel = left.inverse().transform_point(o.pose.unwrap().position());
    assert!(rel.y > 0.05, "above the left controller: {rel:?}");

    rig.backend().aim_away(Hand::Right);
    rig.backend().frame.controllers[0].aim =
        Some(Pose::looking_at(Vec3::new(-0.1, 1.2, -0.2), Vec3::new(-0.1, 1.5, -0.6)).unwrap());
    rig.run_ms(100);
    let pointer_at = rig.app.placement().pose().unwrap();
    let kb_pose = Pose::looking_at(Vec3::new(-0.1, 1.2, -0.2), Vec3::new(-0.1, 1.5, -0.6))
        .unwrap()
        .then(&trimasel_overlay::default_hand_offset());
    assert!((pointer_at.position() - kb_pose.position()).length() < 1e-4);

    // Back to play-space mode.
    let uv = rig.uv(Target::Placement);
    rig.backend().frame.controllers[1].aim = Some(Pose::translation(Vec3::new(0.2, 1.1, 0.0)));
    assert!(rig.backend().aim_at(Hand::Right, kb, uv));
    rig.ticks(30);
    rig.trigger(Hand::Right, 1.0);
    rig.trigger(Hand::Right, 0.0);
    assert_eq!(rig.app.placement().mode(), PlacementMode::Playspace);
    assert_eq!(
        Settings::load(&path).unwrap().placement.mode,
        PlacementMode::Playspace
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn changing_a_setting_keeps_a_copy_of_a_file_that_could_not_be_read() {
    let dir = std::env::temp_dir().join(format!("trimasel-overlay-unread-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.json");
    // A comma is missing after the first value.
    let edited = r#"{ "laser": { "ray_pitch_deg": -12.5 "smoothing": false } }"#;
    std::fs::write(&path, edited).unwrap();
    assert!(Settings::load(&path).is_err());
    let mut rig = Rig::with(Settings::default(), Some(path.clone()), FakeEngine::new());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);

    rig.click(Hand::Right, Target::Placement);
    assert_eq!(rig.app.settings_error, None);
    assert_eq!(
        Settings::load(&path).unwrap().placement.mode,
        PlacementMode::Head
    );
    let backup = dir.join("config.backup.json");
    assert_eq!(
        std::fs::read_to_string(&backup).ok().as_deref(),
        Some(edited)
    );

    // Later changes have nothing left to keep.
    rig.click(Hand::Right, Target::Placement);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn losing_tracking_or_connection_on_the_dragging_hand_cancels_the_grip() {
    let mut rig = Rig::new();
    let hand = Hand::Right;
    rig.aim(hand, Target::DragBar);
    rig.backend().set_grip(hand, true);
    rig.tick();
    assert_eq!(rig.app.placement().dragging(), Some(hand));

    rig.backend().frame.controllers[Hand::Left.index()].connected = false;
    rig.tick();
    assert_eq!(rig.app.placement().dragging(), Some(hand));

    let before = rig.app.placement().pose().unwrap();
    let aim = rig.backend().frame.controllers[hand.index()]
        .aim
        .take()
        .unwrap();
    rig.backend().set_grip(hand, false);
    rig.tick();
    rig.backend().set_grip(hand, true);
    rig.backend().frame.controllers[hand.index()].aim = Some(aim);
    rig.tick();
    assert_eq!(rig.app.placement().dragging(), None);
    rig.backend().frame.controllers[hand.index()].aim =
        Some(Pose::translation(Vec3::new(0.5, 0.0, 0.0)).then(&aim));
    rig.tick();
    assert_eq!(rig.app.placement().pose(), Some(before));
    assert_eq!(rig.app.placement().dragging(), None);
    rig.backend().set_grip(hand, false);
    rig.aim(hand, Target::DragBar);
    rig.backend().set_grip(hand, true);
    rig.tick();
    assert_eq!(rig.app.placement().dragging(), Some(hand));

    rig.backend().frame.controllers[hand.index()].connected = false;
    rig.tick();
    assert_eq!(rig.app.placement().dragging(), None);

    rig.backend().set_grip(hand, false);
    rig.tick();
    rig.backend().frame.controllers[hand.index()].connected = true;
    rig.backend().set_grip(hand, true);
    rig.tick();
    assert_eq!(rig.app.placement().dragging(), None);
    rig.backend().set_grip(hand, false);
    rig.tick();
    rig.backend().set_grip(hand, true);
    rig.tick();
    assert_eq!(rig.app.placement().dragging(), Some(hand));
}

#[test]
fn grip_on_drag_bar_moves_keyboard_and_recenter_brings_it_back() {
    let mut rig = Rig::new();
    let kb = rig.app.keyboard_overlay();
    let before = rig.backend().overlay(kb).pose.unwrap();
    rig.aim(Hand::Right, Target::DragBar);
    rig.backend().set_grip(Hand::Right, true);
    rig.tick();
    assert_eq!(rig.app.placement().dragging(), Some(Hand::Right));
    // Move the hand 20 cm right and turn it to the right.
    let start = rig.backend().frame.controllers[1].aim.unwrap();
    let moved = Pose::translation(Vec3::new(0.2, 0.0, 0.0))
        .then(&start)
        .then(&Pose::rotation_y(-0.3));
    rig.backend().frame.controllers[1].aim = Some(moved);
    rig.ticks(3);
    let during = rig.backend().overlay(kb).pose.unwrap();
    assert!((during.position() - before.position()).length() > 0.15);
    let turned = during.forward().dot(before.forward());
    assert!(turned < 0.99, "the keyboard turned with the hand: {turned}");
    rig.backend().set_grip(Hand::Right, false);
    rig.tick();
    assert_eq!(rig.app.placement().dragging(), None);
    rig.backend().aim_away(Hand::Right);
    rig.ticks(5);
    let after = rig.backend().overlay(kb).pose.unwrap();
    assert_eq!(after, during, "stays where you left it");
    assert!(rig.typed().is_empty(), "dragging types nothing");

    // Turn and step aside, then press Recenter once.
    rig.backend().frame.hmd = Some(Pose::from_yaw(1.2, Vec3::new(0.5, 1.6, 0.5)));
    let recenter_uv = rig.uv(Target::Recenter);
    rig.backend().frame.controllers[1].aim = Some(Pose::translation(Vec3::new(0.2, 1.1, 0.0)));
    assert!(rig.backend().aim_at(Hand::Right, kb, recenter_uv));
    rig.ticks(30);
    rig.trigger(Hand::Right, 1.0);
    rig.trigger(Hand::Right, 0.0);
    let hmd = rig.backend().frame.hmd.unwrap();
    let pose = rig.backend().overlay(kb).pose.unwrap();
    let local = level_head(&hmd).inverse().transform_point(pose.position());
    assert!(
        local.z < -0.6 && local.x.abs() < 1e-3,
        "in front of you again: {local:?}"
    );
}

#[test]
fn a_held_grip_cannot_restart_a_drag_after_suspension() {
    for dashboard in [true, false] {
        let mut rig = Rig::new();
        rig.aim(Hand::Right, Target::DragBar);
        rig.backend().set_grip(Hand::Right, true);
        rig.tick();
        assert_eq!(rig.app.placement().dragging(), Some(Hand::Right));

        rig.backend().frame.dashboard_visible = dashboard;
        rig.backend().frame.headset_active = dashboard;
        rig.backend().set_grip(Hand::Right, false);
        rig.ticks(2);
        assert_eq!(rig.app.placement().dragging(), None);

        rig.backend().frame.dashboard_visible = false;
        rig.backend().frame.headset_active = true;
        rig.backend().set_grip(Hand::Right, true);
        rig.ticks(2);
        assert_eq!(rig.app.placement().dragging(), None);

        rig.backend().set_grip(Hand::Right, false);
        rig.tick();
        rig.backend().set_grip(Hand::Right, true);
        rig.tick();
        assert_eq!(rig.app.placement().dragging(), Some(Hand::Right));
    }
}

#[test]
fn close_keeps_draft_and_launcher_reopens_it() {
    let mut rig = Rig::new();
    rig.click(Hand::Right, rig.key('k'));
    rig.click(Hand::Right, rig.key('a'));
    assert_eq!(rig.preedit(), "ka");
    rig.click(Hand::Right, Target::Close);
    assert!(!rig.app.is_visible());
    let kb = rig.app.keyboard_overlay();
    assert!(!rig.backend().overlay(kb).visible);
    let launcher = rig.app.launcher_overlay();
    assert!(
        rig.backend().overlay(launcher).visible,
        "reopen button on the left hand"
    );
    assert_eq!(rig.preedit(), "ka", "draft kept");
    assert!(rig.sink().is_empty(), "nothing committed on close");
    assert!(
        !rig.calls().iter().any(|c| matches!(
            c,
            EngineCall::Action(EngineAction::Revert | EngineAction::Submit)
        )),
        "no revert or commit on close"
    );

    // Hold the right controller in front of the launcher, point, and pull.
    let lp = rig.backend().overlay(launcher).pose.unwrap();
    rig.backend().frame.controllers[1].aim =
        Some(Pose::translation(lp.position() + lp.z_axis() * 0.3));
    rig.backend().frame.hmd = None;
    let geometry_ok = rig.backend().aim_at(Hand::Right, launcher, [0.5, 0.5]);
    assert!(geometry_ok);
    rig.backend().frame.dashboard_visible = true;
    rig.trigger(Hand::Right, 0.0);
    assert!(!rig.backend().overlay(launcher).visible);
    rig.backend().frame.dashboard_visible = false;
    rig.trigger(Hand::Right, 1.0);
    assert!(
        !rig.app.is_visible(),
        "a held trigger must not reopen the draft"
    );
    rig.trigger(Hand::Right, 0.0);
    rig.backend().frame.headset_active = false;
    rig.tick();
    rig.backend().frame.headset_active = true;
    rig.trigger(Hand::Right, 0.55);
    rig.trigger(Hand::Right, 1.0);
    assert!(
        !rig.app.is_visible(),
        "a partial release must not rearm the launcher"
    );
    rig.trigger(Hand::Right, 0.40);
    rig.trigger(Hand::Right, 1.0);
    assert!(rig.app.is_visible());
    let recovered = Pose::from_yaw(-1.0, Vec3::new(-0.4, 1.6, 0.5));
    rig.backend().frame.hmd = Some(recovered);
    rig.trigger(Hand::Right, 0.0);
    rig.ticks(2);
    let pose = rig.backend().overlay(kb).pose.unwrap();
    let local = level_head(&recovered)
        .inverse()
        .transform_point(pose.position());
    assert!(local.z < -0.6 && local.x.abs() < 1e-3, "{local:?}");
    let view = rig.app.shown_view().unwrap().clone();
    assert!(view.draft_kept, "draft chip shows");
    assert_eq!(rig.preedit(), "ka");
    assert_eq!(rig.typed(), "ka", "the launcher click typed nothing");

    // Clear / Cancel discards it explicitly.
    let clear = rig.kind(KeyKind::Clear);
    rig.click(Hand::Right, clear);
    assert_eq!(rig.preedit(), "");
    assert!(!rig.app.shown_view().unwrap().draft_kept);
}

#[test]
fn reconnecting_with_a_held_trigger_does_not_reopen_the_keyboard() {
    let mut rig = Rig::new();
    rig.click(Hand::Right, Target::Close);
    let launcher = rig.app.launcher_overlay();
    let lp = rig.backend().overlay(launcher).pose.unwrap();
    rig.backend().frame.controllers[1].aim =
        Some(Pose::translation(lp.position() + lp.z_axis() * 0.3));
    assert!(rig.backend().aim_at(Hand::Right, launcher, [0.5, 0.5]));

    rig.backend().frame.controllers[1].connected = false;
    rig.trigger(Hand::Right, 0.0);
    rig.backend().frame.controllers[1].connected = true;
    rig.trigger(Hand::Right, 1.0);
    assert!(!rig.app.is_visible());
    rig.trigger(Hand::Right, 0.5);
    rig.trigger(Hand::Right, 1.0);
    assert!(!rig.app.is_visible());

    rig.trigger(Hand::Right, 0.4);
    rig.trigger(Hand::Right, 1.0);
    assert!(rig.app.is_visible());
}

#[test]
fn click_outside_does_not_close_unless_enabled() {
    let mut rig = Rig::new();
    rig.backend().aim_away(Hand::Right);
    rig.ticks(3);
    rig.trigger(Hand::Right, 1.0);
    rig.trigger(Hand::Right, 0.0);
    assert!(rig.app.is_visible(), "disabled by default");

    let mut s = Settings::default();
    s.laser.dismiss_on_outside_click = true;
    let mut rig = Rig::with(s, None, FakeEngine::new());
    rig.backend().aim_away(Hand::Right);
    rig.ticks(3);
    rig.backend().frame.controllers[Hand::Right.index()].aim = None;
    rig.trigger(Hand::Right, 1.0);
    assert!(rig.app.is_visible(), "no ray to establish an outside click");

    rig.backend().aim_away(Hand::Right);
    rig.ticks(2);
    assert!(rig.app.is_visible(), "still holding the trigger");
    rig.trigger(Hand::Right, 0.0);
    rig.trigger(Hand::Right, 1.0);
    assert!(!rig.app.is_visible());
}

#[test]
fn outside_click_aimed_at_launcher_closes_without_reopening() {
    let mut s = Settings::default();
    s.laser.dismiss_on_outside_click = true;
    let mut rig = Rig::with(s, None, FakeEngine::new());
    let launcher = rig.app.launcher_overlay();
    rig.app.close().unwrap();
    rig.tick();
    let lp = rig.backend().overlay(launcher).pose.unwrap();
    rig.app.open().unwrap();
    rig.tick();

    // Point the right hand at where the launcher will appear on the left hand,
    // without hitting the open keyboard.
    rig.backend().frame.controllers[Hand::Right.index()].aim =
        Some(Pose::translation(lp.position() + lp.z_axis() * 0.3));
    assert!(rig.backend().aim_at(Hand::Right, launcher, [0.5, 0.5]));
    rig.ticks(2);
    assert_eq!(
        rig.app.shown_view().unwrap().hover[Hand::Right.index()],
        None
    );

    rig.backend().haptics.clear();
    rig.trigger(Hand::Right, 1.0);
    assert!(
        !rig.app.is_visible(),
        "dismissing with an outside click must not immediately activate the launcher"
    );
    assert!(rig.backend().overlay(launcher).visible);
    assert!(
        rig.backend().haptics.is_empty(),
        "no launcher press haptic on the close frame: {:?}",
        rig.backend().haptics
    );

    // Holding or partially releasing the same pull still does not reopen.
    rig.ticks(3);
    assert!(!rig.app.is_visible());
    rig.trigger(Hand::Right, 0.55);
    rig.trigger(Hand::Right, 1.0);
    assert!(!rig.app.is_visible());

    // A deliberate new pull reopens the keyboard.
    rig.trigger(Hand::Right, 0.40);
    rig.trigger(Hand::Right, 1.0);
    assert!(rig.app.is_visible());
}

#[test]
fn closing_while_other_hand_pulls_at_launcher_stays_closed() {
    let mut rig = Rig::new();
    let launcher = rig.app.launcher_overlay();
    rig.aim(Hand::Left, Target::Close);
    rig.app.close().unwrap();
    rig.tick();
    let lp = rig.backend().overlay(launcher).pose.unwrap();
    rig.app.open().unwrap();
    rig.ticks(2);
    assert_eq!(
        rig.app.shown_view().unwrap().hover[Hand::Left.index()],
        Some(Target::Close)
    );

    rig.trigger(Hand::Left, 1.0);
    rig.backend().frame.controllers[Hand::Right.index()].aim =
        Some(Pose::translation(lp.position() + lp.z_axis() * 0.3));
    assert!(rig.backend().aim_at(Hand::Right, launcher, [0.5, 0.5]));
    rig.tick();

    // Release Close on the left hand on the same frame the right hand pulls.
    rig.backend().set_trigger(Hand::Left, 0.0);
    rig.backend().set_trigger(Hand::Right, 1.0);
    rig.tick();
    assert!(
        !rig.app.is_visible(),
        "closing with the anchor hand must not immediately activate the launcher"
    );
    assert!(rig.backend().overlay(launcher).visible);

    rig.ticks(2);
    assert!(!rig.app.is_visible());
    rig.trigger(Hand::Right, 0.0);
    rig.trigger(Hand::Right, 1.0);
    assert!(rig.app.is_visible());

    // A partial trigger pull in progress on the close frame must also release
    // before it can activate the launcher.
    rig.aim(Hand::Left, Target::Close);
    rig.trigger(Hand::Left, 1.0);
    rig.backend().frame.controllers[Hand::Right.index()].aim =
        Some(Pose::translation(lp.position() + lp.z_axis() * 0.3));
    assert!(rig.backend().aim_at(Hand::Right, launcher, [0.5, 0.5]));
    rig.trigger(Hand::Right, 0.0);
    rig.backend().set_trigger(Hand::Left, 0.0);
    rig.backend().set_trigger(Hand::Right, 0.55);
    rig.tick();
    assert!(!rig.app.is_visible());
    rig.trigger(Hand::Right, 1.0);
    assert!(
        !rig.app.is_visible(),
        "partial pull across close must not reopen without releasing first"
    );
    rig.trigger(Hand::Right, 0.40);
    rig.trigger(Hand::Right, 1.0);
    assert!(rig.app.is_visible());
}

#[test]
fn launcher_requires_a_fresh_pull_after_appearing() {
    let mut rig = Rig::new();
    let launcher = rig.app.launcher_overlay();
    rig.app.close().unwrap();
    rig.tick();
    let lp = rig.backend().overlay(launcher).pose.unwrap();
    rig.app.open().unwrap();
    rig.tick();

    // Direct `close()` followed immediately by a pull on the first closed tick.
    rig.backend().frame.controllers[Hand::Right.index()].aim =
        Some(Pose::translation(lp.position() + lp.z_axis() * 0.3));
    assert!(rig.backend().aim_at(Hand::Right, launcher, [0.5, 0.5]));
    rig.trigger(Hand::Right, 0.0);
    rig.app.close().unwrap();
    rig.trigger(Hand::Right, 1.0);
    assert!(
        !rig.app.is_visible(),
        "launcher must not fire on the first tick after direct close()"
    );
    assert!(rig.backend().overlay(launcher).visible);
    rig.trigger(Hand::Right, 0.40);
    rig.trigger(Hand::Right, 1.0);
    assert!(rig.app.is_visible());

    // While closed, disconnecting or losing aim on the anchor controller hides
    // the launcher; regaining it on the same frame as a pull must not reopen.
    rig.app.close().unwrap();
    rig.trigger(Hand::Right, 0.0);
    for disconnect in [true, false] {
        let saved_aim = rig.backend().frame.controllers[Hand::Left.index()].aim;
        if disconnect {
            rig.backend().frame.controllers[Hand::Left.index()].connected = false;
        } else {
            rig.backend().frame.controllers[Hand::Left.index()].aim = None;
        }
        rig.trigger(Hand::Right, 0.0);
        assert!(!rig.backend().overlay(launcher).visible);

        rig.backend().frame.controllers[Hand::Left.index()].connected = true;
        rig.backend().frame.controllers[Hand::Left.index()].aim = saved_aim;
        rig.trigger(Hand::Right, 1.0);
        assert!(
            !rig.app.is_visible(),
            "reappearing launcher must not fire on the same frame (disconnect={disconnect})"
        );
        assert!(rig.backend().overlay(launcher).visible);
        rig.trigger(Hand::Right, 0.40);
        rig.trigger(Hand::Right, 1.0);
        assert!(rig.app.is_visible());
        rig.app.close().unwrap();
        rig.trigger(Hand::Right, 0.0);
    }
}

#[test]
fn a_missing_pointer_pose_cannot_rearm_the_launcher() {
    let mut rig = Rig::new();
    rig.app.close().unwrap();
    rig.tick();
    let launcher = rig.app.launcher_overlay();
    let pose = rig.backend().overlay(launcher).pose.unwrap();
    let hand = Hand::Right;
    rig.backend().frame.controllers[hand.index()].aim =
        Some(Pose::translation(pose.position() + pose.z_axis() * 0.3));
    assert!(rig.backend().aim_at(hand, launcher, [0.5, 0.5]));
    let aim = rig.backend().frame.controllers[hand.index()].aim.take();
    rig.trigger(hand, 0.0);
    rig.backend().frame.controllers[hand.index()].aim = aim;
    rig.trigger(hand, 1.0);
    assert!(!rig.app.is_visible());
    rig.trigger(hand, 0.0);
    rig.trigger(hand, 1.0);
    assert!(rig.app.is_visible());
}

#[test]
fn nonfinite_trigger_does_not_open_or_rearm_launcher() {
    let mut rig = Rig::new();
    let launcher = rig.app.launcher_overlay();
    rig.click(Hand::Right, Target::Close);
    let lp = rig.backend().overlay(launcher).pose.unwrap();
    rig.backend().frame.controllers[Hand::Right.index()].aim =
        Some(Pose::translation(lp.position() + lp.z_axis() * 0.3));
    assert!(rig.backend().aim_at(Hand::Right, launcher, [0.5, 0.5]));

    for invalid in [f32::INFINITY, f32::NAN, f32::NEG_INFINITY] {
        // From released: a non-finite trigger neither opens nor leaves the launcher armed.
        rig.trigger(Hand::Right, 0.0);
        rig.trigger(Hand::Right, invalid);
        assert!(!rig.app.is_visible(), "opened on {invalid}");
        rig.trigger(Hand::Right, 1.0);
        assert!(
            !rig.app.is_visible(),
            "opened after {invalid} without release"
        );
        rig.trigger(Hand::Right, 0.55);
        rig.trigger(Hand::Right, 1.0);
        assert!(!rig.app.is_visible(), "partial release after {invalid}");

        // While already held: a non-finite sample does not count as a release.
        rig.trigger(Hand::Right, invalid);
        rig.trigger(Hand::Right, 1.0);
        assert!(!rig.app.is_visible(), "rearmed by {invalid} while held");

        // Releasing to the release threshold rearms the launcher.
        rig.trigger(Hand::Right, 0.40);
        rig.trigger(Hand::Right, 1.0);
        assert!(rig.app.is_visible(), "deliberate click after {invalid}");

        rig.app.close().unwrap();
        rig.tick();
    }
}

#[test]
fn dashboard_resume_with_a_partial_pull_waits_for_release() {
    let mut rig = Rig::new();
    let hand = Hand::Right;
    let g = rig.key('g');
    rig.aim(hand, g);
    rig.backend().frame.dashboard_visible = true;
    rig.ticks(2);
    rig.backend().frame.dashboard_visible = false;
    rig.trigger(hand, 0.55);
    rig.trigger(hand, 1.0);
    rig.trigger(hand, 0.0);
    assert_eq!(rig.typed(), "");
    rig.click(hand, g);
    assert_eq!(rig.typed(), "g");
}

#[test]
fn dashboard_open_releases_presses_without_firing() {
    let mut rig = Rig::new();
    let g = rig.key('g');
    rig.aim(Hand::Right, g);
    rig.trigger(Hand::Right, 1.0);
    assert_eq!(rig.app.shown_view().unwrap().pressed[1], Some(g));
    // The dashboard opens; SteamVR withholds buttons (trigger reads 0).
    rig.backend().frame.dashboard_visible = true;
    rig.backend().set_trigger(Hand::Right, 0.0);
    rig.ticks(20);
    assert_eq!(rig.typed(), "", "no click from the forced release");
    let view = rig.app.shown_view().unwrap().clone();
    assert_eq!(view.pressed, [None, None]);
    assert_eq!(view.hover, [None, None], "no stuck hover");
    // The dashboard closes while the trigger is still held.
    rig.backend().frame.dashboard_visible = false;
    rig.trigger(Hand::Right, 1.0);
    rig.ticks(10);
    rig.trigger(Hand::Right, 0.0);
    assert_eq!(
        rig.typed(),
        "",
        "held trigger after the dashboard does not click"
    );
    rig.trigger(Hand::Right, 1.0);
    rig.trigger(Hand::Right, 0.0);
    assert_eq!(rig.typed(), "g", "next deliberate click works");
}

#[test]
fn dashboard_stops_backspace_and_rearms_each_hand_independently() {
    for deleting in Hand::ALL {
        let typing = deleting.other();
        let mut rig = Rig::new();
        let backspace = rig.kind(KeyKind::Backspace);
        let letter = rig.key('k');
        rig.aim(deleting, backspace);
        rig.aim(typing, letter);
        rig.trigger(typing, 1.0);
        rig.trigger(deleting, 1.0);
        rig.run_ms(650);
        let sent = rig.sink();
        assert!(sent.len() >= 2, "Backspace was repeating");
        assert_eq!(
            rig.app.shown_view().unwrap().pressed[typing.index()],
            Some(letter)
        );

        // The dashboard reports both triggers up while they are still held.
        rig.backend().frame.dashboard_visible = true;
        for hand in Hand::ALL {
            rig.backend().set_trigger(hand, 0.0);
        }
        rig.ticks(2);
        assert_eq!(rig.app.shown_view().unwrap().pressed, [None, None]);
        rig.backend().frame.dashboard_visible = false;
        rig.backend().set_trigger(deleting, 1.0);
        rig.trigger(typing, 1.0);
        rig.run_ms(650);
        rig.trigger(typing, 0.0);
        assert_eq!(rig.typed(), "");
        assert_eq!(rig.sink(), sent);

        // Only the typing hand has released. The other must not erase its draft.
        rig.click(typing, letter);
        rig.run_ms(650);
        rig.trigger(deleting, 0.0);
        assert_eq!(rig.preedit(), "k");
        assert_eq!(rig.sink(), sent);
        rig.click(deleting, backspace);
        assert_eq!(rig.preedit(), "");
        assert_eq!(rig.sink(), sent);
    }
}

#[test]
fn a_held_trigger_must_be_released_after_reconnecting() {
    let mut rig = Rig::new();
    let hand = Hand::Right;
    let g = rig.key('g');
    let f = rig.key('f');
    rig.aim(Hand::Left, f);
    rig.trigger(Hand::Left, 1.0);
    rig.aim(hand, g);
    rig.trigger(hand, 1.0);
    rig.backend().frame.controllers[hand.index()].connected = false;
    rig.trigger(hand, 0.0);
    assert_eq!(rig.app.shown_view().unwrap().pressed, [Some(f), None]);

    rig.backend().frame.controllers[hand.index()].connected = true;
    rig.trigger(hand, 1.0);
    rig.trigger(hand, 0.0);
    assert_eq!(rig.typed(), "", "reconnecting must not start a click");

    rig.trigger(Hand::Left, 0.0);
    rig.click(hand, g);
    assert_eq!(rig.typed(), "fg");
}

#[test]
fn headset_standby_releases_presses_and_repeat() {
    let mut rig = Rig::new();
    let bs = rig.kind(KeyKind::Backspace);
    rig.aim(Hand::Left, bs);
    rig.trigger(Hand::Left, 1.0);
    rig.run_ms(500);
    let before = rig.calls().len();
    assert!(before >= 1, "repeat started");
    rig.backend().frame.headset_active = false;
    rig.run_ms(1000);
    assert_eq!(rig.calls().len(), before, "repeat stops in standby");
    rig.backend().frame.headset_active = true;
    rig.run_ms(500);
    assert_eq!(rig.calls().len(), before, "still held: no new presses");
    rig.trigger(Hand::Left, 0.0);
    assert_eq!(rig.calls().len(), before);
}

#[test]
fn a_reordered_candidate_requires_a_fresh_press_in_the_strip_and_grid() {
    for grid in [false, true] {
        for (hold_ms, expected, cancelled) in [(800, "a1", false), (2400, "a0", true)] {
            let (engine, calls) = FakeEngine::new();
            let engine = engine.with_async_reorder(Duration::from_millis(1100));
            let mut rig = Rig::with(Settings::default(), None, (engine, calls));
            rig.click(Hand::Right, rig.key('a'));
            rig.click(Hand::Right, rig.kind(KeyKind::Space));
            let target = if grid {
                rig.click(Hand::Right, Target::More);
                Target::GridCell(1)
            } else {
                Target::Candidate(1)
            };
            rig.aim(Hand::Left, target);
            rig.trigger(Hand::Left, 1.0);
            assert_eq!(rig.app.shown_view().unwrap().candidates[1].text, "a1");
            rig.run_ms(hold_ms);
            let view = rig.app.shown_view().unwrap();
            assert_eq!(
                view.pressed[Hand::Left.index()],
                (!cancelled).then_some(target)
            );
            assert_eq!(view.candidates[1].text, expected);
            rig.trigger(Hand::Left, 0.0);
            if cancelled {
                assert!(
                    rig.sink().is_empty(),
                    "stale press committed in grid={grid}"
                );
                assert!(
                    !rig.calls()
                        .iter()
                        .any(|c| matches!(c, EngineCall::Action(EngineAction::SelectCandidate(_))))
                );
                assert_eq!(rig.app.shown_view().unwrap().grid_open, grid);
                rig.click(Hand::Left, target);
            }
            assert_eq!(rig.sink(), vec![SinkEvent::Text(expected.into())]);
        }
    }
}

#[test]
fn opening_the_grid_cancels_a_strip_release_in_the_same_frame() {
    let mut rig = Rig::new();
    rig.click(Hand::Right, rig.key('a'));
    rig.click(Hand::Right, rig.kind(KeyKind::Space));
    rig.aim(Hand::Left, Target::More);
    rig.aim(Hand::Right, Target::Candidate(1));
    rig.trigger(Hand::Left, 1.0);
    rig.trigger(Hand::Right, 1.0);
    rig.backend().set_trigger(Hand::Left, 0.0);
    rig.trigger(Hand::Right, 0.0);
    assert!(rig.sink().is_empty());
    assert!(rig.app.shown_view().unwrap().grid_open);
    rig.click(Hand::Right, Target::GridCell(1));
    assert_eq!(rig.sink(), vec![SinkEvent::Text("a1".into())]);
}

#[test]
fn candidates_freeze_under_the_laser_until_it_leaves() {
    let (engine, calls) = FakeEngine::new();
    let engine = engine.with_async_reorder(Duration::from_millis(100));
    let mut rig = Rig::with(Settings::default(), None, (engine, calls));
    rig.click(Hand::Right, rig.key('k'));
    rig.click(Hand::Right, rig.key('a'));
    // Hover candidate 2 before converting so the laser is already there.
    rig.aim(Hand::Left, Target::Candidate(1));
    rig.click(Hand::Right, rig.kind(KeyKind::Space));
    let first: Vec<String> = rig
        .app
        .shown_view()
        .unwrap()
        .candidates
        .iter()
        .map(|c| c.text.clone())
        .collect();
    assert_eq!(first[0], "ka0");
    // The asynchronous reorder arrives while the left laser hovers.
    rig.run_ms(300);
    assert!(rig.app.controller().candidates_frozen());
    let shown: Vec<String> = rig
        .app
        .shown_view()
        .unwrap()
        .candidates
        .iter()
        .map(|c| c.text.clone())
        .collect();
    assert_eq!(shown, first, "list does not move under the laser");
    // Clicking the frozen slot picks the text you saw, not its new slot.
    rig.trigger(Hand::Left, 1.0);
    rig.trigger(Hand::Left, 0.0);
    let selected = rig.calls().into_iter().rev().find_map(|c| match c {
        EngineCall::Action(EngineAction::SelectCandidate(id)) => Some(id.0),
        _ => None,
    });
    // "ka1" moved from index 1 to index 2 after the reorder.
    assert_eq!(selected, Some(2));
    assert_eq!(rig.sink().last(), Some(&SinkEvent::Text("ka1".into())));
}

#[test]
fn unrepresentable_async_delay_keeps_candidates_selectable() {
    let (engine, calls) = FakeEngine::new();
    let engine = engine.with_async_reorder(Duration::MAX);
    let mut rig = Rig::with(Settings::default(), None, (engine, calls));
    rig.click(Hand::Right, rig.key('a'));
    rig.click(Hand::Right, rig.kind(KeyKind::Space));
    rig.run_ms(300);
    assert_eq!(rig.app.shown_view().unwrap().candidates[0].text, "a0");
    rig.click(Hand::Right, Target::Candidate(0));
    assert_eq!(rig.sink().last(), Some(&SinkEvent::Text("a0".into())));
}

#[test]
fn frozen_candidates_update_when_the_laser_leaves_or_time_runs_out() {
    let (engine, calls) = FakeEngine::new();
    let engine = engine.with_async_reorder(Duration::from_millis(50));
    let mut rig = Rig::with(Settings::default(), None, (engine, calls));
    rig.click(Hand::Right, rig.key('n'));
    rig.aim(Hand::Left, Target::Candidate(0));
    rig.click(Hand::Right, rig.kind(KeyKind::Space));
    rig.run_ms(200);
    assert!(rig.app.controller().candidates_frozen());
    rig.run_ms(HOVER_LOCK_MAX.as_millis() as u64);
    assert!(
        !rig.app.controller().candidates_frozen(),
        "hover-lock expires"
    );
    assert_eq!(rig.app.shown_view().unwrap().candidates[0].text, "n8");
}

#[test]
fn number_keys_pick_candidates_while_converting() {
    let mut rig = Rig::new();
    rig.click(Hand::Right, rig.key('a'));
    rig.click(Hand::Right, rig.key('3'));
    assert_eq!(rig.preedit(), "a3", "digits type while composing");
    rig.click(Hand::Right, rig.kind(KeyKind::Space));
    assert!(rig.app.shown_view().unwrap().digits_select);
    rig.click(Hand::Right, rig.key('3'));
    assert_eq!(rig.sink().last(), Some(&SinkEvent::Text("a32".into())));
}

#[test]
fn shifted_number_row_types_symbols_instead_of_picking_candidates() {
    use trimasel_ui::ShiftState;

    let mut rig = Rig::new();
    let shift = rig.kind(KeyKind::Shift);
    let symbols = rig.kind(KeyKind::Symbols);
    let space = rig.kind(KeyKind::Space);
    let clear = rig.kind(KeyKind::Clear);

    // One-shot Shift turns `1`..`7` into `!`..`&`; pressing `#` types `#`
    // and releases Shift instead of picking candidate 3.
    rig.click(Hand::Right, rig.key('a'));
    rig.click(Hand::Right, space);
    assert!(rig.app.shown_view().unwrap().digits_select);
    rig.click(Hand::Right, shift);
    assert!(!rig.app.shown_view().unwrap().digits_select);
    rig.click(Hand::Right, rig.key('3'));
    assert_eq!(rig.sink().last(), Some(&SinkEvent::Text("a0".into())));
    assert_eq!(rig.preedit(), "#");
    assert_eq!(
        rig.calls().last(),
        Some(&EngineCall::Key(KeyStroke::plain(Key::Char('#'))))
    );
    assert_eq!(rig.app.shown_view().unwrap().shift, ShiftState::Off);

    // Turning Shift back off restores candidate selection on the number row.
    rig.click(Hand::Right, clear);
    rig.click(Hand::Right, rig.key('b'));
    rig.click(Hand::Right, space);
    rig.click(Hand::Right, shift);
    assert!(!rig.app.shown_view().unwrap().digits_select);
    rig.run_ms(500);
    rig.click(Hand::Right, shift);
    assert_eq!(rig.app.shown_view().unwrap().shift, ShiftState::Off);
    assert!(rig.app.shown_view().unwrap().digits_select);
    rig.click(Hand::Right, rig.key('2'));
    assert_eq!(rig.sink().last(), Some(&SinkEvent::Text("b1".into())));

    // Caps Lock keeps typing symbols from the number row while converting.
    rig.click(Hand::Right, rig.key('c'));
    rig.click(Hand::Right, space);
    rig.aim(Hand::Right, shift);
    for _ in 0..2 {
        rig.trigger(Hand::Right, 1.0);
        rig.trigger(Hand::Right, 0.0);
    }
    assert_eq!(rig.app.shown_view().unwrap().shift, ShiftState::Locked);
    assert!(!rig.app.shown_view().unwrap().digits_select);
    rig.click(Hand::Right, rig.key('1'));
    assert_eq!(rig.sink().last(), Some(&SinkEvent::Text("c0".into())));
    assert_eq!(rig.preedit(), "!");
    assert_eq!(rig.app.shown_view().unwrap().shift, ShiftState::Locked);

    // On the Symbols layer, the number row types digits and is not marked
    // for candidate selection; returning to Letters restores it.
    rig.click(Hand::Right, shift);
    rig.click(Hand::Right, clear);
    rig.click(Hand::Right, rig.key('d'));
    rig.click(Hand::Right, space);
    rig.click(Hand::Right, symbols);
    assert!(!rig.app.shown_view().unwrap().digits_select);
    rig.click(Hand::Right, symbols);
    assert!(rig.app.shown_view().unwrap().digits_select);
    rig.click(Hand::Right, symbols);
    assert!(!rig.app.shown_view().unwrap().digits_select);
    rig.click(Hand::Right, rig.key('2'));
    assert_eq!(rig.sink().last(), Some(&SinkEvent::Text("d0".into())));
    assert_eq!(rig.preedit(), "2");
}

#[test]
fn more_opens_the_grid_and_grid_cells_select() {
    let mut rig = Rig::new();
    rig.click(Hand::Right, rig.key('x'));
    rig.click(Hand::Right, rig.kind(KeyKind::Space));
    rig.click(Hand::Right, Target::More);
    assert!(rig.app.shown_view().unwrap().grid_open);
    rig.click(Hand::Right, Target::GridCell(8));
    assert_eq!(rig.sink().last(), Some(&SinkEvent::Text("x8".into())));
    assert!(!rig.app.shown_view().unwrap().grid_open);
}

#[test]
fn a_held_trigger_cannot_select_another_candidate_when_aim_returns() {
    for hand in Hand::ALL {
        let mut rig = Rig::new();
        rig.click(hand, rig.key('x'));
        rig.click(hand, rig.kind(KeyKind::Space));
        rig.click(hand, Target::More);
        rig.aim(hand, Target::GridCell(8));
        rig.trigger(hand, 1.0);
        let aim = rig.backend().frame.controllers[hand.index()].aim.take();
        // A missing pose can coincide with a zero trigger sample.
        rig.trigger(hand, 0.0);
        assert_eq!(rig.app.shown_view().unwrap().pressed[hand.index()], None);

        rig.backend().frame.controllers[hand.index()].aim = aim;
        rig.backend().set_trigger(hand, 1.0);
        rig.aim(hand, Target::GridCell(2));
        rig.trigger(hand, 0.0);
        assert!(rig.sink().is_empty());
        assert!(rig.app.shown_view().unwrap().grid_open);
        rig.click(hand, Target::GridCell(2));
        assert_eq!(rig.sink(), [SinkEvent::Text("x2".into())]);
    }
}

#[test]
fn grid_detail_follows_the_locked_hand_then_the_remaining_laser_on_tracking_loss() {
    use trimasel_ui::{Item, Strings, Theme, build_scene};

    let assert_detail = |rig: &Rig, expected: [&str; 2]| {
        let layout = rig.app.layout();
        let view = rig.app.shown_view().unwrap();
        let scene = build_scene(layout, view, &Theme::default(), &Strings::japanese());
        let labels: Vec<_> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Text { rect, text, .. }
                    if layout.strip.contains(rect.center()) && rect.right() <= layout.more.x =>
                {
                    Some(text.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(labels, expected);
    };

    for held in Hand::ALL {
        let other = held.other();
        let mut rig = Rig::new();
        rig.click(held, rig.key('x'));
        rig.click(held, rig.kind(KeyKind::Space));
        rig.click(held, Target::More);
        rig.aim(held, Target::GridCell(8));
        rig.trigger(held, 1.0);
        rig.aim(other, Target::GridCell(2));
        let view = rig.app.shown_view().unwrap();
        assert_eq!(view.pressed[held.index()], Some(Target::GridCell(8)));
        assert_eq!(view.hover[other.index()], Some(Target::GridCell(2)));
        assert_detail(&rig, ["9", "x8"]);

        rig.backend().frame.controllers[held.index()].aim = None;
        rig.tick();
        assert_detail(&rig, ["3", "x2"]);
        rig.trigger(held, 0.0);
        assert!(rig.sink().is_empty());
        rig.trigger(other, 1.0);
        rig.trigger(other, 0.0);
        assert_eq!(rig.sink(), [SinkEvent::Text("x2".into())]);
    }
}

#[test]
fn clicking_a_withdrawn_grid_candidate_restores_the_keys() {
    let (engine, calls) = FakeEngine::new();
    let engine = engine.with_async_withdrawal(Duration::from_millis(500));
    let mut rig = Rig::with(Settings::default(), None, (engine, calls));
    rig.click(Hand::Right, rig.key('x'));
    rig.click(Hand::Right, rig.kind(KeyKind::Space));
    rig.click(Hand::Right, Target::More);
    rig.aim(Hand::Right, Target::GridCell(1));
    rig.run_ms(600);
    assert!(rig.app.controller().candidates_frozen());

    rig.trigger(Hand::Right, 1.0);
    rig.trigger(Hand::Right, 0.0);
    let view = rig.app.shown_view().unwrap();
    assert!(view.candidates.is_empty());
    assert!(!view.grid_open);
    assert!(rig.sink().is_empty());
    rig.click(Hand::Right, rig.key('a'));
    assert_eq!(rig.typed(), "xa");
}

#[test]
fn shift_is_one_shot_and_double_press_locks() {
    let mut rig = Rig::new();
    let shift = rig.kind(KeyKind::Shift);
    rig.click(Hand::Right, shift);
    rig.click(Hand::Right, rig.key('v'));
    rig.click(Hand::Right, rig.key('r'));
    assert_eq!(rig.typed(), "Vr");
    // Two presses in quick succession lock it.
    rig.aim(Hand::Right, shift);
    for _ in 0..2 {
        rig.trigger(Hand::Right, 1.0);
        rig.trigger(Hand::Right, 0.0);
    }
    rig.click(Hand::Right, rig.key('o'));
    rig.click(Hand::Right, rig.key('k'));
    assert_eq!(rig.typed(), "VrOK");
    let uppercase_shifted = rig
        .calls()
        .into_iter()
        .any(|c| c == EngineCall::Key(KeyStroke::shifted(Key::Char('O'))));
    assert!(uppercase_shifted);
}

fn block_text_after_control(initial: &str) -> (Rig, std::sync::mpsc::Receiver<SinkEvent>) {
    use std::sync::mpsc;
    use trimasel_overlay::EmitterSink;
    use trimasel_platform::{ControlKey, EmitError, TextEmitter};

    struct BlockAfterControl {
        block_next: bool,
        delivered: mpsc::Sender<SinkEvent>,
    }

    impl TextEmitter for BlockAfterControl {
        fn emit_control(&mut self, key: ControlKey) -> Result<(), EmitError> {
            let forwarded = match key {
                ControlKey::Left => Key::Left,
                ControlKey::Tab => Key::Tab,
                other => panic!("unexpected control: {other:?}"),
            };
            self.delivered
                .send(SinkEvent::Key(forwarded.into()))
                .unwrap();
            self.block_next = true;
            Ok(())
        }

        fn emit_text(&mut self, text: &str) -> Result<(), EmitError> {
            // The key was sent, but its effect could not be confirmed.
            if std::mem::take(&mut self.block_next) {
                return Err(EmitError::Blocked {
                    inserted: 0,
                    total: 1,
                    delivered_bytes: 0,
                    os_code: 0,
                });
            }
            self.delivered
                .send(SinkEvent::Text(text.to_owned()))
                .unwrap();
            Ok(())
        }
    }

    let (delivered, events) = mpsc::channel();
    use trimasel_conversion::{ConversionEngine, SessionHandle};
    let (mut engine, calls) = FakeEngine::new();
    for ch in initial.chars() {
        engine
            .send_key(SessionHandle(1), Key::Char(ch).into())
            .unwrap();
    }
    let controller = KeyboardController::new(
        EngineHost::ready(Box::new(engine)),
        Box::new(EmitterSink::new(BlockAfterControl {
            block_next: false,
            delivered,
        })),
    );
    let rig = Rig::with_controller(
        Settings::default(),
        None,
        controller,
        Default::default(),
        calls,
    );
    (rig, events)
}

#[test]
fn tab_inside_a_commit_is_not_replayed_by_retry_or_discard() {
    for button in [0, 1] {
        // One commit reaches the real EmitterSink, which splits it at Tab.
        let (mut rig, events) = block_text_after_control("ab\t日😀");
        rig.click(Hand::Right, rig.kind(KeyKind::Enter));
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            [
                SinkEvent::Text("ab".into()),
                SinkEvent::Key(Key::Tab.into())
            ]
        );
        assert_eq!(rig.app.controller().undelivered(), "日😀");
        assert!(rig.app.shown_view().unwrap().panel.is_some());

        rig.click(Hand::Left, Target::PanelButton(button));
        rig.ticks(5);
        assert!(rig.app.controller().undelivered().is_empty());
        assert!(rig.app.shown_view().unwrap().panel.is_none());
        if button == 0 {
            assert_eq!(events.try_recv().unwrap(), SinkEvent::Text("日😀".into()));
        }
        assert!(events.try_iter().next().is_none());
        rig.click(Hand::Right, rig.key('z'));
        rig.click(Hand::Right, rig.kind(KeyKind::Enter));
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            [SinkEvent::Text("z".into())]
        );
    }
}

#[test]
fn retry_stopping_at_a_second_tab_keeps_only_the_new_suffix() {
    let (mut rig, events) = block_text_after_control("ab\t日\t😀𠮷");
    rig.click(Hand::Right, rig.kind(KeyKind::Enter));
    let tab = SinkEvent::Key(Key::Tab.into());
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        [SinkEvent::Text("ab".into()), tab.clone()]
    );
    assert_eq!(rig.app.controller().undelivered(), "日\t😀𠮷");

    // Discard was pressed for the original suffix. The other hand's
    // retry sends the middle field and Tab before delivery stops again.
    rig.aim(Hand::Left, Target::PanelButton(1));
    rig.trigger(Hand::Left, 1.0);
    rig.click(Hand::Right, Target::PanelButton(0));
    rig.trigger(Hand::Left, 0.0);
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        [SinkEvent::Text("日".into()), tab]
    );
    assert_eq!(rig.app.controller().undelivered(), "😀𠮷");
    let view = rig.app.shown_view().unwrap();
    assert_eq!(
        view.panel.as_ref().unwrap().lines.last().unwrap(),
        "まだ送れていない文字：😀𠮷"
    );

    rig.click(Hand::Left, Target::PanelButton(0));
    rig.ticks(5);
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        [SinkEvent::Text("😀𠮷".into())]
    );
    assert!(rig.app.controller().undelivered().is_empty());
    assert!(rig.app.shown_view().unwrap().panel.is_none());
}

fn composing_x_after_left() -> (Rig, std::sync::mpsc::Receiver<SinkEvent>) {
    let (mut rig, events) = block_text_after_control("");
    rig.click(Hand::Left, rig.kind(KeyKind::Left));
    rig.click(Hand::Right, rig.key('x'));
    assert_eq!(rig.preedit(), "x");
    (rig, events)
}

fn blocked_commit_after_left() -> (Rig, std::sync::mpsc::Receiver<SinkEvent>) {
    let (mut rig, events) = composing_x_after_left();
    rig.click(Hand::Right, rig.kind(KeyKind::Enter));
    assert_eq!(rig.app.controller().undelivered(), "x");
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        [SinkEvent::Key(Key::Left.into())]
    );

    (rig, events)
}

#[test]
fn releasing_a_held_letter_under_a_retry_notice_does_not_type_it() {
    for button in [0, 1] {
        let (mut rig, events) = composing_x_after_left();
        rig.aim(Hand::Left, rig.key('y'));
        rig.trigger(Hand::Left, 1.0);
        rig.click(Hand::Right, rig.kind(KeyKind::Enter));
        assert_eq!(rig.app.controller().undelivered(), "x");
        assert!(rig.app.shown_view().unwrap().panel.is_some());

        // The notice now covers the key that the left hand pressed.
        rig.trigger(Hand::Left, 0.0);
        assert_eq!(rig.typed(), "x");
        assert!(rig.preedit().is_empty());
        assert_eq!(rig.app.controller().undelivered(), "x");
        assert_eq!(
            events.try_iter().collect::<Vec<_>>(),
            [SinkEvent::Key(Key::Left.into())]
        );

        rig.click(Hand::Right, Target::PanelButton(button));
        assert!(rig.app.shown_view().unwrap().panel.is_none());
        assert_eq!(rig.app.controller().undelivered(), "");
        rig.click(Hand::Left, rig.key('z'));
        rig.click(Hand::Left, rig.kind(KeyKind::Enter));
        let mut expected = Vec::new();
        if button == 0 {
            expected.push(SinkEvent::Text("x".into()));
        }
        expected.push(SinkEvent::Text("z".into()));
        assert_eq!(events.try_iter().collect::<Vec<_>>(), expected);
    }
}

#[test]
fn discard_after_left_keeps_the_next_commit_free_of_blocked_text() {
    let (mut rig, events) = blocked_commit_after_left();
    rig.click(Hand::Left, Target::PanelButton(1));
    assert_eq!(rig.app.controller().undelivered(), "");
    let view = rig.app.shown_view().unwrap();
    assert!(view.panel.is_none());
    assert!(view.preview.context.is_empty());
    assert!(events.try_iter().next().is_none());

    rig.click(Hand::Right, rig.key('y'));
    rig.click(Hand::Right, rig.kind(KeyKind::Enter));
    rig.ticks(5);
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        [SinkEvent::Text("y".into())]
    );
    assert_eq!(rig.app.shown_view().unwrap().preview.context, "y");
    assert_eq!(rig.app.controller().undelivered(), "");
}

#[test]
fn retry_after_left_sends_only_the_blocked_commit_once() {
    let (mut rig, events) = blocked_commit_after_left();
    rig.click(Hand::Right, Target::PanelButton(0));
    rig.ticks(5);
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        [SinkEvent::Text("x".into())]
    );
    assert_eq!(rig.app.controller().undelivered(), "");
    assert!(rig.app.shown_view().unwrap().panel.is_none());
}

#[test]
fn blocked_forwarded_space_can_be_sent_again() {
    use trimasel_overlay::EmitterSink;
    use trimasel_platform::{ControlKey, EmitError, TextEmitter};

    struct RefuseOnce(bool);

    impl TextEmitter for RefuseOnce {
        fn emit_text(&mut self, text: &str) -> Result<(), EmitError> {
            assert_eq!(text, " ");
            if std::mem::take(&mut self.0) {
                return Err(EmitError::Blocked {
                    inserted: 0,
                    total: 2,
                    delivered_bytes: 0,
                    os_code: 5,
                });
            }
            Ok(())
        }

        fn emit_control(&mut self, _: ControlKey) -> Result<(), EmitError> {
            panic!("expected a printable space")
        }
    }

    let (engine, calls) = FakeEngine::new();
    let controller = KeyboardController::new(
        EngineHost::ready(Box::new(engine)),
        Box::new(EmitterSink::new(RefuseOnce(true))),
    );
    let mut rig = Rig::with_controller(
        Settings::default(),
        None,
        controller,
        Default::default(),
        calls,
    );
    rig.click(Hand::Right, rig.kind(KeyKind::Space));
    assert_eq!(rig.app.controller().undelivered(), " ");
    rig.click(Hand::Right, Target::PanelButton(0));
    assert_eq!(rig.app.controller().undelivered(), "");
    let view = rig.app.shown_view().unwrap();
    assert!(view.panel.is_none());
    assert_eq!(view.preview.context, " ");
}

#[test]
fn enter_without_composition_goes_to_the_target_field() {
    let mut rig = Rig::new();
    rig.click(Hand::Right, rig.key('h'));
    rig.click(Hand::Right, rig.kind(KeyKind::Enter));
    rig.click(Hand::Right, rig.kind(KeyKind::Space));
    assert_eq!(rig.app.shown_view().unwrap().preview.context, "h ");
    rig.click(Hand::Right, rig.kind(KeyKind::Enter));
    assert!(rig.app.shown_view().unwrap().preview.context.is_empty());
    assert_eq!(
        rig.sink(),
        vec![
            SinkEvent::Text("h".into()),
            SinkEvent::Key(Key::Space.into()),
            SinkEvent::Key(Key::Enter.into())
        ]
    );
}

#[test]
fn canvas_is_rendered_only_when_it_changes() {
    let mut rig = Rig::new();
    let kb = rig.app.keyboard_overlay();
    rig.backend().aim_away(Hand::Right);
    rig.backend().aim_away(Hand::Left);
    rig.ticks(5);
    let uploads = rig.backend().overlay(kb).uploads;
    rig.ticks(100);
    assert_eq!(
        rig.backend().overlay(kb).uploads,
        uploads,
        "idle frames upload nothing"
    );
    rig.aim(Hand::Right, rig.key('j'));
    let after = rig.backend().overlay(kb).uploads;
    assert!(
        after > uploads && after <= uploads + 2,
        "hover change uploads once: {}",
        after - uploads
    );
}

#[test]
fn quit_request_ends_the_loop() {
    let mut rig = Rig::new();
    rig.backend().frame.quit_requested = true;
    assert_eq!(rig.tick(), TickOutcome::Exit);
}

#[test]
fn keys_typed_during_engine_warm_up_are_not_dropped() {
    let (engine, _calls) = FakeEngine::new();
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let sink = RecordingSink::new();
    let events = sink.handle();
    let host = EngineHost::start_in_background(move || {
        let _ = wait.recv();
        Box::new(engine)
    });
    let controller = KeyboardController::new(host, Box::new(sink));
    let mut app = OverlayApp::new(
        MockVrBackend::new(),
        controller,
        Renderer::new(&NoFonts),
        Settings::default(),
        None,
    )
    .unwrap();
    let mut now = std::time::Instant::now();
    app.tick(now).unwrap();
    assert_eq!(app.shown_view().unwrap().engine, EngineStatus::Starting);
    let kb = app.keyboard_overlay();
    let l = app.layout().clone();
    let uv = l.point_to_uv(
        l.target_rect(Target::Key(
            l.find_char(trimasel_ui::Layer::Letters, 'o').unwrap(),
        ))
        .center(),
    );
    assert!(app.backend_mut().aim_at(Hand::Right, kb, uv));
    for _ in 0..30 {
        now += common::FRAME;
        app.tick(now).unwrap();
    }
    for v in [1.0, 0.0] {
        app.backend_mut().set_trigger(Hand::Right, v);
        now += common::FRAME;
        app.tick(now).unwrap();
    }
    assert_eq!(
        *events.lock().unwrap(),
        vec![SinkEvent::Text("o".into())],
        "typed directly"
    );
    release.send(()).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while app.shown_view().unwrap().engine == EngineStatus::Starting {
        assert!(std::time::Instant::now() < deadline, "engine did not start");
        std::thread::sleep(Duration::from_millis(1));
        now += common::FRAME;
        app.tick(now).unwrap();
    }
    assert_eq!(app.shown_view().unwrap().engine, EngineStatus::Ready);
}
