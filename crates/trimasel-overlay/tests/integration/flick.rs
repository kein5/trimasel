use super::*;
use trimasel_ui::kana::{FlickDirection as Dir, KanaLayout};

fn flick_board() -> Wired {
    let mut w = Wired::new();
    w.click(Target::ToggleKana);
    w.click(Target::ToggleFlick);
    assert_eq!(w.view().kana.unwrap().layout, KanaLayout::Flick);
    w
}

fn pad(i: usize) -> Target {
    Target::FlickPad(i, None)
}

fn slide(w: &mut Wired, hand: Hand, i: usize, x: f32, y: f32) {
    let [u, v] = w.rig.uv(pad(i));
    w.rig.aim_uv(hand, [u + x / 1600., v + y / 800.]);
}

fn flick(w: &mut Wired, hand: Hand, i: usize, x: f32, y: f32) {
    w.rig.aim(hand, pad(i));
    w.rig.trigger(hand, 1.);
    slide(w, hand, i, x, y);
    w.rig.trigger(hand, 0.);
}

#[test]
fn each_hand_can_choose_all_five_vowels_then_commit_once() {
    for hand in Hand::ALL {
        let mut w = flick_board();
        for (dx, dy) in [(0., 0.), (-64., 0.), (0., -64.), (64., 0.), (0., 64.)] {
            flick(&mut w, hand, 1, dx, dy);
        }
        assert_eq!(w.preedit(), "かきくけこ");
        assert!(w.sent().is_empty());
        w.click(Target::KanaCell(59));
        assert_eq!(w.sent(), "かきくけこ");
    }
}

#[test]
fn flick_direction_is_previewed_per_hand_and_only_the_release_types() {
    let mut w = flick_board();
    for hand in Hand::ALL {
        w.rig.aim(hand, pad(1));
        w.rig.trigger(hand, 1.);
    }
    slide(&mut w, Hand::Left, 1, -64., 0.);
    slide(&mut w, Hand::Right, 1, 0., 64.);
    assert_eq!(
        w.view().pressed,
        [
            Some(Target::FlickPad(1, Some(Dir::Left))),
            Some(Target::FlickPad(1, Some(Dir::Down)))
        ]
    );
    assert!(w.preedit().is_empty());
    w.rig.trigger(Hand::Left, 0.);
    slide(&mut w, Hand::Right, 1, 0., -64.);
    w.rig.trigger(Hand::Right, 0.);
    assert_eq!(w.preedit(), "きく");
}

#[test]
fn a_fast_flick_uses_the_release_position_even_with_smoothing() {
    for hand in Hand::ALL {
        let mut w = flick_board();
        let kb = w.rig.app.keyboard_overlay();
        w.rig.aim(hand, pad(5));
        w.rig.trigger(hand, 1.);
        let [u, v] = w.rig.uv(pad(5));
        assert!(w.rig.backend().aim_at(hand, kb, [u - 64. / 1600., v]));
        w.rig.trigger(hand, 0.);
        assert_eq!(w.preedit(), "ひ");
    }
}

#[test]
fn a_stroke_starts_where_the_trigger_was_pulled_and_can_be_redirected() {
    for hand in Hand::ALL {
        let mut w = flick_board();
        // Both endpoints are right of the center. The movement is to the left.
        slide(&mut w, hand, 1, 130., 0.);
        w.rig.trigger(hand, 1.);
        slide(&mut w, hand, 1, 80., 50.);
        assert_eq!(w.view().pressed[hand.index()], Some(pad(1)));
        slide(&mut w, hand, 1, 66., 0.);
        w.rig.trigger(hand, 0.);
        assert_eq!(w.preedit(), "き");

        w.rig.aim(hand, pad(3));
        w.rig.trigger(hand, 1.);
        w.rig.backend().frame.dashboard_visible = true;
        w.rig.tick();
        w.rig.backend().frame.dashboard_visible = false;
        slide(&mut w, hand, 3, 0., -64.);
        w.rig.trigger(hand, 0.);
        assert_eq!(w.preedit(), "き");
        flick(&mut w, hand, 3, 0., -64.);
        assert_eq!(w.preedit(), "きつ");
    }
}

#[test]
fn only_a_valid_release_consumes_a_modifier_or_types() {
    let mut w = flick_board();
    let hand = Hand::Right;
    for (dx, dy) in [(32., 0.), (55., 55.), (-64., 0.)] {
        flick(&mut w, hand, 7, dx, dy); // between zones, diagonal, missing vowel
    }
    for dx in [200., 900.] {
        w.rig.aim(hand, pad(4));
        w.rig.trigger(hand, 1.);
        slide(&mut w, hand, 4, dx, 0.);
        slide(&mut w, hand, 4, 0., 0.);
        w.rig.trigger(hand, 0.);
    }
    assert!(w.preedit().is_empty());
    w.click(Target::KanaCell(12)); // semi-voiced
    flick(&mut w, hand, 5, 48., -48.);
    assert!(w.view().kana.unwrap().modifier.is_some());
    flick(&mut w, hand, 5, 0., 0.);
    flick(&mut w, hand, 10, 0., -64.);
    assert_eq!(w.preedit(), "ぱん");
    assert!(!w.view().can_toggle_kana);
    w.click(Target::KanaCell(11));
    w.click(Target::KanaCell(0)); // voiced
    flick(&mut w, hand, 1, 0., 0.);
    assert_eq!(w.preedit(), "ぱが");
    w.click(Target::KanaCell(48));
    assert!(w.preedit().is_empty());
    assert!(w.sent().is_empty());
}

#[test]
fn lost_tracking_or_a_changed_face_requires_a_fresh_press() {
    for hand in Hand::ALL {
        let mut w = flick_board();
        w.rig.aim(hand, pad(1));
        w.rig.trigger(hand, 1.);
        w.rig.backend().frame.controllers[hand.index()].aim = None;
        w.rig.tick();
        slide(&mut w, hand, 1, 0., 64.);
        w.rig.trigger(hand, 0.);
        for switch in [Target::KanaCell(0), Target::ToggleFlick] {
            w.rig.aim(hand, pad(1));
            w.rig.trigger(hand, 1.);
            w.rig.click(hand.other(), switch);
            w.rig.trigger(hand, 0.);
        }
        assert_eq!(w.view().kana, Some(Default::default()));
        assert!(w.preedit().is_empty());
        w.click(Target::ToggleKana);
        w.type_keys("ka ");
        assert!(w.view().kana.is_none());
        assert!(!w.preedit().is_empty());
        assert!(w.sent().is_empty());
    }
}

#[test]
fn a_new_field_cancels_the_stroke_and_keeps_both_drafts_separate() {
    let mut w = Wired::with_server();
    w.click(Target::ToggleKana);
    w.click(Target::ToggleFlick);
    flick(&mut w, Hand::Right, 0, 64., 0.);
    w.rig.aim(Hand::Left, pad(2));
    w.rig.trigger(Hand::Left, 1.);
    let client = w.connect("test");
    open(&client, "flick", "chat", FieldHint::Chat, "");
    w.until("chat opened", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.rig.trigger(Hand::Left, 0.);
    assert!(w.view().kana.is_none());
    assert!(w.preedit().is_empty());
    w.click(Target::ToggleKana);
    w.click(Target::ToggleFlick);
    flick(&mut w, Hand::Left, 1, -64., 0.);
    w.click(Target::KanaCell(24)); // small
    flick(&mut w, Hand::Right, 7, 0., 64.);
    flick(&mut w, Hand::Left, 0, 0., -64.);
    flick(&mut w, Hand::Right, 5, 0., 0.);
    w.until("reading", |w| w.preedit() == "きょうは");
    w.click(Target::KanaCell(47)); // convert
    w.until("conversion", |w| w.preedit() == "今日は");
    w.click(Target::KanaCell(59));
    let commit = next_commit(&client);
    assert_eq!(commit.text, "今日は");
    assert!(!commit.submit_field);
    ack(&client, &commit, true);
    w.until("inserted", |w| w.view().preview.context == "今日は");
    drop(client);
    w.until("chat closed", |w| {
        w.rig.app.controller().remote_field().is_none()
    });
    assert_eq!(w.view().kana.unwrap().layout, KanaLayout::Flick);
    assert_eq!(w.preedit(), "え");
    assert!(w.sent().is_empty());
}
