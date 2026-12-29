use super::*;
use trimasel_ui::kana::{CELLS, KanaModifier::*, KanaPage};

fn letter(c: char) -> KeyKind {
    KeyKind::Char {
        base: c,
        shifted: c,
    }
}

impl Wired {
    fn kana_target(&self, key: KeyKind) -> Target {
        let page = self.view().kana.expect("kana keyboard");
        Target::KanaCell(
            (0..CELLS)
                .find(|&i| page.key(i) == Some(key))
                .expect("visible key"),
        )
    }

    fn kana_press(&mut self, key: KeyKind) {
        self.click(self.kana_target(key));
    }
}

#[test]
fn variants_are_one_shot_and_cancel_leaves_the_draft_alone() {
    let mut w = Wired::new();
    w.click(w.rig.kind(KeyKind::Shift));
    w.click(Target::ToggleKana);
    w.kana_press(KeyKind::KanaModifier(Voiced));
    w.kana_press(letter('が'));
    assert_eq!(w.view().kana, Some(KanaPage::default()));
    assert!(!w.view().can_toggle_kana);
    w.kana_press(KeyKind::KanaModifier(Small));
    w.kana_press(KeyKind::Clear);
    assert_eq!(w.preedit(), "が");
    w.kana_press(KeyKind::KanaModifier(SemiVoiced));
    w.kana_press(letter('ぴ'));
    w.kana_press(KeyKind::KanaModifier(Small));
    w.kana_press(letter('ゅ'));
    w.kana_press(letter('ー'));
    w.kana_press(KeyKind::Backspace);
    assert_eq!(w.preedit(), "がぴゅ");
    w.kana_press(KeyKind::Clear);
    assert!(w.preedit().is_empty());
    assert_eq!(w.sent(), "");
    w.click(Target::ToggleKana);
    assert!(w.view().kana.is_none());
    w.type_keys("kyouha ");
    assert_eq!(w.preedit(), "今日は");
    assert!(!w.view().can_toggle_kana);
}

#[test]
fn conversion_can_return_to_the_reading_or_commit_from_the_grid() {
    let mut w = Wired::new();
    w.click(Target::ToggleKana);
    w.kana_press(letter('き'));
    w.kana_press(KeyKind::KanaModifier(Small));
    for c in "ょうは".chars() {
        w.kana_press(letter(c));
    }
    w.kana_press(KeyKind::Space);
    assert_eq!(w.preedit(), "今日は");
    assert!(!w.view().digits_select);
    w.kana_press(KeyKind::Clear);
    assert_eq!(w.preedit(), "きょうは");
    assert!(w.sent().is_empty());
    w.kana_press(KeyKind::Space);
    let i = w.candidates().iter().position(|s| s == "京は").unwrap();
    w.click(Target::More);
    assert!(w.view().grid_open);
    w.click(Target::GridCell(i));
    assert_eq!(w.rig.sink(), [SinkEvent::Text("京は".into())]);
    assert!(w.view().can_toggle_kana);
    assert!(w.store.is_empty());
}

#[test]
fn chat_converts_kana_once_and_restores_the_generic_draft() {
    let mut w = Wired::with_server();
    w.click(Target::ToggleKana);
    w.kana_press(letter('あ'));
    let client = w.connect("test");
    open(&client, "kana", "chat", FieldHint::Chat, "");
    w.until("chat opened", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    assert!(w.view().kana.is_none());
    w.click(Target::ToggleKana);
    w.kana_press(letter('わ'));
    w.kana_press(letter('か'));
    w.kana_press(KeyKind::KanaModifier(Small));
    w.kana_press(letter('っ'));
    w.kana_press(letter('た'));
    w.until("reading", |w| w.preedit() == "わかった");
    w.kana_press(KeyKind::Space);
    w.until("converted", |w| w.preedit() == "分かった");
    w.kana_press(KeyKind::Clear);
    w.until("reading restored", |w| w.preedit() == "わかった");
    w.kana_press(KeyKind::Space);
    w.until("converted again", |w| w.preedit() == "分かった");
    w.kana_press(KeyKind::Enter);
    let commit = next_commit(&client);
    assert_eq!(commit.text, "分かった");
    assert!(!commit.submit_field);
    ack(&client, &commit, true);
    w.until("chat committed", |w| w.view().preview.context == "分かった");
    drop(client);
    w.until("chat closed", |w| {
        w.rig.app.controller().remote_field().is_none()
    });
    assert_eq!(w.preedit(), "あ");
    assert_eq!(w.view().kana, Some(KanaPage::default()));
    assert!(w.sent().is_empty());
    w.kana_press(KeyKind::Enter);
    assert_eq!(w.sent(), "あ");
}

#[test]
fn restricted_fields_and_private_typing_never_show_kana() {
    let mut w = Wired::with_server();
    w.click(Target::ToggleKana);
    for hint in [FieldHint::Password, FieldHint::AsciiOnly] {
        let client = w.connect("test");
        open(&client, "restricted", "field", hint, "");
        w.until("restricted field", |w| {
            w.rig.app.controller().remote_field().is_some()
        });
        w.click(Target::ToggleKana);
        assert!(!w.view().can_toggle_kana);
        assert!(w.view().kana.is_none());
        drop(client);
        w.until("field closed", |w| {
            w.rig.app.controller().remote_field().is_none()
        });
        assert!(w.view().kana.is_some());
    }
    w.kana_press(letter('う'));
    w.click(Target::Menu);
    w.click(Target::MenuItem(0));
    w.click(Target::Menu);
    assert!(w.view().private);
    assert!(!w.view().can_toggle_kana);
    assert!(w.view().kana.is_none());
    assert!(w.preedit().is_empty());
    assert!(w.sent().is_empty());
}

#[test]
fn a_held_key_cannot_type_the_other_hands_replacement() {
    for hand in Hand::ALL {
        let mut w = Wired::new();
        w.rig.aim(hand, w.rig.key('k'));
        w.rig.trigger(hand, 1.0);
        w.rig.click(hand.other(), Target::ToggleKana);
        w.rig.trigger(hand, 0.0);
        assert!(w.preedit().is_empty());
        let ka = w.kana_target(letter('か'));
        w.rig.aim(hand, ka);
        w.rig.trigger(hand, 1.0);
        w.rig
            .click(hand.other(), w.kana_target(KeyKind::KanaModifier(Voiced)));
        w.rig.trigger(hand, 0.0);
        assert!(w.preedit().is_empty());
        assert_eq!(ka, w.kana_target(letter('が')));
        w.rig.click(hand, ka);
        assert_eq!(w.preedit(), "が");
        let confirm = w.kana_target(KeyKind::Enter);
        w.rig.aim(hand, confirm);
        w.rig.trigger(hand, 1.0);
        w.rig.click(hand.other(), confirm);
        w.rig.trigger(hand, 0.0);
        assert_eq!(w.sent(), "が", "a held commit must not become Enter");
    }
}

#[test]
fn two_simultaneous_confirmations_in_chat_never_submit_the_field() {
    let mut w = Wired::with_server();
    let client = w.connect("test");
    open(&client, "two", "chat", FieldHint::Chat, "");
    w.until("chat opened", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.click(Target::ToggleKana);
    w.kana_press(letter('に'));
    w.until("reading", |w| w.preedit() == "に");
    let confirm = w.kana_target(KeyKind::Enter);
    for hand in Hand::ALL {
        w.rig.aim(hand, confirm);
        w.rig.trigger(hand, 1.0);
    }
    for hand in Hand::ALL {
        w.rig.backend().set_trigger(hand, 0.0);
    }
    w.rig.tick();
    let commit = next_commit(&client);
    assert_eq!(commit.text, "に");
    assert!(!commit.submit_field);
    ack(&client, &commit, true);
    w.until("first commit", |w| w.preedit().is_empty());
    w.kana_press(letter('わ'));
    w.until("next reading", |w| w.preedit() == "わ");
    w.kana_press(KeyKind::Enter);
    let next = next_commit(&client);
    assert_eq!(next.text, "わ");
    assert!(!next.submit_field);
    ack(&client, &next, true);
}

#[test]
fn empty_cells_on_an_active_page_are_not_outside_the_keyboard() {
    let mut settings = Settings::default();
    settings.laser.dismiss_on_outside_click = true;
    let mut rig = Rig::with(settings, None, common::FakeEngine::new());
    rig.click(Hand::Left, Target::ToggleKana);
    rig.click(Hand::Left, Target::KanaCell(12)); // は row variants only
    rig.click(Hand::Right, Target::KanaCell(10)); // no semi-voiced あ
    assert!(rig.app.is_visible());
    assert!(rig.sink().is_empty());
}

#[test]
fn saved_phrases_and_the_kana_switch_have_separate_slots() {
    let mut w = Wired::new();
    w.rig.app.controller_mut().set_phrase_file(
        std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("kana-no-phrases.txt"),
    );
    w.rig.tick();
    let ctx = w.view().hit_context();
    let layout = w.rig.app.layout();
    for t in [Target::OpenPhrases, Target::ToggleKana] {
        assert_eq!(layout.hit(layout.target_rect(t).center(), &ctx), Some(t));
    }
    w.click(Target::ToggleKana);
    assert!(!w.view().phrases_available);
    w.click(Target::ToggleKana);
    assert!(w.view().phrases_available);
    w.click(Target::OpenPhrases);
    assert!(w.view().panel.is_some());
    assert!(!w.view().can_toggle_kana);
}
