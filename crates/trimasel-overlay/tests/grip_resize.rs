//! Check the overlay's dimensions and input through the same backend.

mod common;

use common::Rig;
use trimasel_ui::Target;
use trimasel_vr::{Hand, Pose, Vec3};

fn width(rig: &mut Rig) -> f32 {
    let kb = rig.app.keyboard_overlay();
    rig.backend().overlay(kb).width_m
}

fn span(rig: &mut Rig, meters: f32) {
    for (hand, x) in [(Hand::Left, -meters / 2.0), (Hand::Right, meters / 2.0)] {
        let pose = rig.backend().controller_mut(hand).aim.as_mut().unwrap();
        let mut position = pose.position();
        position.x = x;
        pose.set_position(position);
    }
    rig.tick();
}

fn release_both(rig: &mut Rig) {
    for hand in Hand::ALL {
        rig.backend().set_grip(hand, false);
    }
    rig.tick();
}

fn grab_both(rig: &mut Rig) {
    for hand in Hand::ALL {
        rig.aim(hand, Target::DragBar);
    }
    for hand in Hand::ALL {
        rig.backend().set_grip(hand, true);
    }
    rig.tick();
}

#[test]
fn two_grips_resize_about_the_center_and_either_hand_can_keep_moving() {
    for first in Hand::ALL {
        let mut rig = Rig::new();
        let kb = rig.app.keyboard_overlay();
        rig.aim(first, Target::DragBar);
        rig.backend().set_grip(first, true);
        rig.tick();
        rig.aim(first.other(), Target::DragBar);
        rig.backend().set_grip(first.other(), true);
        rig.tick();
        let center = rig.backend().overlay(kb).pose.unwrap();
        // Controllers start 40 cm apart. Double the span, then halve it.
        span(&mut rig, 0.8);
        assert!((width(&mut rig) - 1.24).abs() < 1e-5);
        span(&mut rig, 0.2);
        assert!((width(&mut rig) - 0.31).abs() < 1e-5);
        assert_eq!(rig.backend().overlay(kb).pose.unwrap(), center);

        rig.backend().set_grip(first, false);
        rig.ticks(2);
        let held = first.other();
        let after = rig.backend().overlay(kb).pose.unwrap();
        assert!((after.position() - center.position()).length() < 1e-5);
        let hand = rig.backend().controller_mut(held);
        hand.aim = Some(Pose::translation(Vec3::X * 0.1).then(&hand.aim.unwrap()));
        rig.tick();
        let moved = rig.backend().overlay(kb).pose.unwrap();
        assert!((moved.position().x - center.position().x - 0.1).abs() < 1e-5);
        assert!((width(&mut rig) - 0.31).abs() < 1e-5);
        assert!(rig.typed().is_empty());
    }
}

#[test]
fn both_width_limits_keep_lasers_aligned_with_the_outer_keys() {
    let mut rig = Rig::new();
    for (distance, expected) in [(0.15, 0.3), (0.9, 1.5)] {
        grab_both(&mut rig);
        span(&mut rig, distance);
        assert_eq!(width(&mut rig), expected);
        release_both(&mut rig);
        assert_eq!(width(&mut rig), expected);
        for (hand, c) in [(Hand::Left, 'q'), (Hand::Right, 'p')] {
            let key = rig.key(c);
            rig.click(hand, key);
        }
    }
    assert_eq!(rig.typed(), "qpqp");
}

#[test]
fn tracking_loss_cancels_both_grips_even_with_a_release_in_the_same_frame() {
    for lost in Hand::ALL {
        for disconnect in [false, true] {
            let mut rig = Rig::new();
            let kb = rig.app.keyboard_overlay();
            grab_both(&mut rig);
            let before = rig.backend().overlay(kb).pose;
            span(&mut rig, 0.6);
            assert!(width(&mut rig) > 0.9);
            let saved = *rig.backend().controller_mut(lost);
            let hand = rig.backend().controller_mut(lost);
            hand.grip = false;
            if disconnect {
                hand.connected = false;
            } else {
                hand.aim = None;
            }
            rig.tick();
            assert_eq!(width(&mut rig), 0.62);
            *rig.backend().controller_mut(lost) = saved;
            span(&mut rig, 0.7);
            assert_eq!(rig.backend().overlay(kb).pose, before);
            assert_eq!(width(&mut rig), 0.62);
            for hand in Hand::ALL {
                rig.backend().set_grip(hand, false);
            }
            span(&mut rig, 0.4);
            grab_both(&mut rig);
            span(&mut rig, 0.2);
            assert!((width(&mut rig) - 0.31).abs() < 1e-5);
        }
    }
}

#[test]
fn dashboard_standby_and_close_discard_the_preview_and_require_a_new_grip() {
    for interruption in ["dashboard", "standby", "close"] {
        let mut rig = Rig::new();
        grab_both(&mut rig);
        span(&mut rig, 0.8);
        assert!(width(&mut rig) > 1.2);
        match interruption {
            "dashboard" => rig.backend().frame.dashboard_visible = true,
            "standby" => rig.backend().frame.headset_active = false,
            _ => rig.app.close().unwrap(),
        }
        rig.tick();
        rig.backend().frame.dashboard_visible = false;
        rig.backend().frame.headset_active = true;
        rig.app.open().unwrap();
        rig.tick();
        for hand in Hand::ALL {
            rig.aim(hand, Target::DragBar);
        }
        span(&mut rig, 0.4);
        assert_eq!(width(&mut rig), 0.62);
        assert_eq!(rig.app.placement().dragging(), None);
        assert!(rig.typed().is_empty());
    }
}

#[test]
fn a_trigger_held_through_a_resize_needs_a_fresh_press_to_type() {
    let mut rig = Rig::new();
    grab_both(&mut rig);
    let key = rig.key('r');
    for hand in Hand::ALL {
        rig.backend().set_trigger(hand, 1.0);
    }
    span(&mut rig, 0.65);
    for hand in Hand::ALL {
        rig.aim(hand, key);
        rig.backend().set_grip(hand, false);
    }
    rig.tick();
    for hand in Hand::ALL {
        rig.trigger(hand, 0.0);
    }
    assert!(rig.calls().is_empty());
    rig.click(Hand::Left, key);
    assert_eq!(rig.typed(), "r");
}

#[test]
fn squeezing_away_from_the_bar_never_joins_the_drag() {
    let mut rig = Rig::new();
    rig.aim(Hand::Right, Target::DragBar);
    rig.backend().set_grip(Hand::Right, true);
    rig.tick();
    rig.backend().set_grip(Hand::Left, true);
    rig.tick();
    rig.aim(Hand::Left, Target::DragBar);
    span(&mut rig, 0.6);
    assert_eq!(width(&mut rig), 0.62);
    assert_eq!(rig.app.placement().dragging(), Some(Hand::Right));
}

#[test]
fn head_tracking_loss_restores_the_last_confirmed_width() {
    let mut rig = Rig::new();
    grab_both(&mut rig);
    span(&mut rig, 0.6);
    release_both(&mut rig);
    let confirmed = width(&mut rig);
    assert!((confirmed - 0.93).abs() < 1e-5);
    grab_both(&mut rig);
    span(&mut rig, 0.8);
    assert!(width(&mut rig) > 1.2);
    let hmd = rig.backend().frame.hmd.take();
    rig.tick();
    rig.backend().frame.hmd = hmd;
    span(&mut rig, 0.4);
    assert_eq!(width(&mut rig), confirmed);
}

#[test]
fn hand_mode_has_its_own_width_limits_and_the_other_modes_share_a_width() {
    let mut rig = Rig::new();
    grab_both(&mut rig);
    span(&mut rig, 0.6);
    release_both(&mut rig);
    rig.click(Hand::Right, Target::Placement);
    assert!((width(&mut rig) - 0.93).abs() < 1e-5);
    rig.click(Hand::Right, Target::Placement);
    assert_eq!(width(&mut rig), 0.36);

    // Grab the board with the free hand, then point the anchor at the bar.
    for (distance, expected) in [(0.08, 0.2), (0.9, 0.8)] {
        for hand in [Hand::Right, Hand::Left] {
            let x = if hand == Hand::Right { 0.1 } else { -0.1 };
            rig.backend().controller_mut(hand).aim =
                Some(Pose::translation(Vec3::new(x, 1.3, 0.0)));
            rig.aim(hand, Target::DragBar);
            rig.backend().set_grip(hand, true);
            rig.tick();
        }
        span(&mut rig, distance);
        release_both(&mut rig);
        assert_eq!(width(&mut rig), expected);
        // Approach from the front of both the flat and curved panel.
        let pose = rig.app.placement().pose().unwrap();
        rig.backend().controller_mut(Hand::Right).aim =
            Some(Pose::translation(pose.position() + pose.z_axis() * 0.35));
        let key = rig.key('q');
        rig.click(Hand::Right, key);
    }
    assert_eq!(rig.typed(), "qq");
    rig.click(Hand::Right, Target::Placement);
    assert!((width(&mut rig) - 0.93).abs() < 1e-5);
    rig.click(Hand::Right, Target::Placement);
    rig.click(Hand::Right, Target::Placement);
    assert_eq!(width(&mut rig), 0.8);
    assert_eq!(rig.app.settings().placement.anchored_width_m, 0.36);
    assert_eq!(rig.app.settings().placement.width_m, 0.62);
}

#[test]
fn a_negligible_starting_span_does_not_magnify_jitter() {
    let mut rig = Rig::new();
    span(&mut rig, 0.001);
    grab_both(&mut rig);
    span(&mut rig, 0.003);
    assert_eq!(width(&mut rig), 0.62);
    release_both(&mut rig);
    span(&mut rig, 0.05);
    grab_both(&mut rig);
    span(&mut rig, 0.1);
    assert!((width(&mut rig) - 1.24).abs() < 1e-5);
}
