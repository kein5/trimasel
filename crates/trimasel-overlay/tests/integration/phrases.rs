use super::*;
use Target::{MenuItem as Item, OpenPhrases, PanelButton as Button};
use std::fs;
use std::path::PathBuf;

struct File(PathBuf);

impl File {
    fn attach(w: &mut Wired, text: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("phrases-{}-{id}.txt", std::process::id()));
        fs::write(&path, text).unwrap();
        w.rig.app.controller_mut().set_phrase_file(path.clone());
        w.rig.tick();
        Self(path)
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[test]
fn preview_and_cancel_never_type_or_collect_history() {
    let mut w = Wired::new();
    let text = "\u{feff}山頂で合流しましょう。\r\n\r\n青い橋で待っています🌉\r\n";
    let file = File::attach(&mut w, text);
    w.type_keys("ame \n");
    assert_eq!(w.sent(), "雨");
    let calls = w.engine_calls();
    w.click(OpenPhrases);
    assert_eq!(w.panel().items.len(), 2);
    w.click(Item(1));
    assert_eq!(w.panel().lines, ["青い橋で待っています🌉"]);
    w.click(Button(1));
    assert_eq!(w.panel().items.len(), 2);
    w.click(Button(2));
    assert!(w.view().panel.is_none());
    assert_eq!(w.sent(), "雨");
    w.click(OpenPhrases);
    w.click(Item(1));
    w.click(Button(0));
    assert_eq!(w.sent(), "雨青い橋で待っています🌉");
    assert_eq!(w.engine_calls(), calls);
    assert_eq!(fs::read_to_string(&file.0).unwrap(), text);
}

#[test]
fn deletion_requires_a_separate_press_and_preserves_other_lines() {
    let mut w = Wired::new();
    let text = "\u{feff}最初\r\n消す文\r\n\n最後";
    let file = File::attach(&mut w, text);
    w.click(OpenPhrases);
    w.click(Item(1));
    w.click(Button(4));
    assert_eq!(w.panel().lines, ["消す文"]);
    w.click(Button(1));
    assert_eq!(fs::read_to_string(&file.0).unwrap(), text);
    w.click(Button(4));
    w.click(Button(0));
    assert_eq!(
        fs::read_to_string(&file.0).unwrap(),
        "\u{feff}最初\r\n\n最後"
    );
    assert_eq!(w.panel().items.len(), 2);
    assert!(w.sent().is_empty());
}

#[test]
fn editing_the_file_invalidates_both_insert_and_delete() {
    let mut w = Wired::new();
    let file = File::attach(&mut w, "星を眺めます");
    for delete in [false, true] {
        w.click(OpenPhrases);
        w.click(Item(0));
        if delete {
            w.click(Button(4));
        }
        let replacement = if delete { "銀河" } else { "夕空" };
        fs::write(&file.0, replacement).unwrap();
        w.click(Button(0));
        assert_eq!(fs::read_to_string(&file.0).unwrap(), replacement);
        assert!(w.sent().is_empty());
        assert!(w.panel().items.is_empty());
        w.click(Button(2));
    }
}

#[test]
fn switching_to_a_private_field_drops_the_preview_and_a_held_confirmation() {
    let mut w = Wired::with_server();
    let _file = File::attach(&mut w, "列の最後にいます。");
    w.click(OpenPhrases);
    w.click(Item(0));
    w.rig.aim(Hand::Left, Button(0));
    w.rig.trigger(Hand::Left, 1.0);
    let client = w.connect("astarot");
    open(&client, "locked", "secret", FieldHint::Password, "");
    w.until("private field", |w| w.view().private);
    assert!(!w.view().phrases_available && w.view().panel.is_none());
    w.rig.trigger(Hand::Left, 0.0);
    drop(client);
    w.until("field closed", |w| {
        w.rig.app.controller().remote_field().is_none()
    });
    assert!(w.view().panel.is_none());
    assert!(w.sent().is_empty());
    w.control.set_private(true);
    w.rig.tick();
    assert!(!w.view().phrases_available);
    w.control.set_private(false);
    w.type_keys("ame");
    assert!(!w.view().phrases_available);
    assert!(!w.preedit().is_empty());
}

#[test]
fn the_local_field_only_receives_the_confirmed_literal_without_submit() {
    let mut w = Wired::with_server();
    let _file = File::attach(&mut w, "波の音が聞こえます。\n一緒に歩こう");
    let client = w.connect("astarot");
    open(&client, "phrases", "greeting", FieldHint::Chat, "");
    w.until("field active", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.click(OpenPhrases);
    w.click(Item(0));
    w.click(Button(2));
    w.click(OpenPhrases);
    w.click(Item(1));
    w.click(Button(0));
    let commit = next_commit(&client);
    assert_eq!(commit.text, "一緒に歩こう");
    assert!(!commit.submit_field);
    ack(&client, &commit, true);
    assert!(w.sent().is_empty());
}

#[test]
fn old_presses_cannot_choose_a_different_line_or_delete_a_phrase() {
    let mut w = Wired::new();
    let text = "春\n夏\n秋\n冬\n朝\n夕方\n夜\n";
    let file = File::attach(&mut w, text);
    w.click(OpenPhrases);
    w.rig.aim(Hand::Left, Item(0));
    w.rig.trigger(Hand::Left, 1.0);
    w.click(Button(1));
    w.rig.trigger(Hand::Left, 0.0);
    assert_eq!(w.panel().items[0].label, "夜");
    w.click(Item(0));
    w.rig.aim(Hand::Left, Button(0));
    w.rig.trigger(Hand::Left, 1.0);
    w.click(Button(4));
    w.rig.trigger(Hand::Left, 0.0);
    assert_eq!(fs::read_to_string(&file.0).unwrap(), text);
    assert_eq!(w.panel().lines, ["夜"]);
    w.click(Button(0));
    assert_eq!(w.panel().items[0].label, "春");
    assert_eq!(w.panel().note, "1 / 1");
    assert_eq!(
        fs::read_to_string(&file.0).unwrap(),
        "春\n夏\n秋\n冬\n朝\n夕方\n"
    );
    assert!(w.sent().is_empty());
}

#[test]
fn two_triggers_can_only_confirm_one_unambiguous_action() {
    let mut w = Wired::new();
    let file = File::attach(&mut w, "桟橋に着きました");
    w.click(OpenPhrases);
    w.click(Item(0));
    for (left, right) in [(0, 2), (2, 0), (0, 0)] {
        for (hand, i) in [(Hand::Left, left), (Hand::Right, right)] {
            w.rig.aim(hand, Button(i));
            w.rig.trigger(hand, 1.0);
        }
        w.rig.backend().set_trigger(Hand::Left, 0.0);
        w.rig.backend().set_trigger(Hand::Right, 0.0);
        w.rig.tick();
        if left != right {
            assert!(w.sent().is_empty());
            assert_eq!(w.panel().lines, ["桟橋に着きました"]);
        }
    }
    assert_eq!(w.sent(), "桟橋に着きました");
    assert_eq!(fs::read_to_string(&file.0).unwrap(), w.sent());
}

#[test]
fn a_partial_insert_retries_only_the_missing_suffix() {
    let mut w = Wired::new();
    let _file = File::attach(&mut w, "灯🌙と空");
    w.click(OpenPhrases);
    w.click(Item(0));
    *w.mode.lock().unwrap() = SinkMode::BlockAfter(2);
    w.click(Button(0));
    assert_eq!(w.sent(), "灯🌙");
    assert_eq!(w.rig.app.controller().undelivered(), "と空");
    *w.mode.lock().unwrap() = SinkMode::Deliver;
    w.click(Button(0));
    assert_eq!(w.sent(), "灯🌙と空");
    assert!(w.view().panel.is_none());
}

#[test]
fn deleting_the_last_phrase_and_reopening_an_empty_file_show_instructions() {
    let mut w = Wired::new();
    let file = File::attach(&mut w, "木陰へ行こう\n");
    for t in [OpenPhrases, Item(0), Button(4), Button(0)] {
        w.click(t);
    }
    assert_eq!(fs::read_to_string(&file.0).unwrap(), "");
    let help = w.panel();
    assert!(help.items.is_empty());
    assert!(help.lines.iter().any(|s| s.contains("phrases.txt")));
    w.click(Button(2));
    fs::remove_file(&file.0).unwrap();
    w.click(OpenPhrases);
    assert_eq!(w.panel(), help);
    assert!(!file.0.exists());
}

#[test]
fn a_second_application_cannot_receive_a_held_confirmation() {
    let mut w = Wired::with_server();
    let _file = File::attach(&mut w, "流星群を見にきました");
    let first = w.connect("astarot");
    open(&first, "one", "greeting", FieldHint::Chat, "");
    w.until("first field", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.click(OpenPhrases);
    w.click(Item(0));
    w.rig.aim(Hand::Right, Button(0));
    w.rig.trigger(Hand::Right, 1.0);
    drop(first);
    w.until("field closed", |w| {
        w.rig.app.controller().remote_field().is_none()
    });
    let other = w.connect("astarot");
    open(&other, "one", "greeting", FieldHint::Chat, "");
    w.until("other field", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    w.rig.trigger(Hand::Right, 0.0);
    assert!(w.view().panel.is_none());
    w.type_keys("ame \n");
    assert_eq!(next_commit(&other).text, "雨");
    assert!(w.sent().is_empty());
}

#[test]
fn the_server_checks_the_opening_controls_and_composition_at_delivery() {
    use trimasel_conversion::Key;
    let mut w = Wired::with_server();
    let client = w.connect("astarot");
    open(&client, "queued", "chat", FieldHint::Chat, "");
    w.until("field active", |w| {
        w.rig.app.controller().remote_field().is_some()
    });
    let host = w.runtime.as_ref().unwrap().host();
    let opening = &w.rig.app.controller().remote_field().unwrap().opening;
    assert!(host.insert_phrase(Default::default(), "別の欄".into()));
    for text in ["改行\n", "\t", "別\u{2028}行", "段落\u{2029}"] {
        assert!(host.insert_phrase(opening.clone(), text.into()));
    }
    assert!(host.key(Key::Char('a').into()));
    assert!(host.insert_phrase(opening.clone(), "入力中".into()));
    assert!(host.key(Key::Enter.into()));
    assert_eq!(next_commit(&client).text, "あ");
}

#[test]
fn private_typing_dismisses_the_open_preview_without_revealing_it_again() {
    let mut w = Wired::new();
    let _file = File::attach(&mut w, "雲を追いかけています");
    w.click(OpenPhrases);
    w.click(Item(0));
    assert!(w.view().panel.is_some());
    w.control.set_private(true);
    w.rig.tick();
    assert!(!w.view().phrases_available && w.view().panel.is_none());
    w.control.set_private(false);
    w.rig.tick();
    assert!(w.view().phrases_available && w.view().panel.is_none());
    assert!(w.sent().is_empty());
}

#[test]
fn browser_check_sends_literal_phrases_and_editing_keys_in_order() {
    use SinkEvent::{Key as Stroke, Text};
    use trimasel_conversion::Key;

    fn insert(w: &mut Wired, index: usize) {
        w.click(OpenPhrases);
        w.click(Item(index));
        w.click(Button(0));
    }

    let mut w = Wired::new();
    let _file = File::attach(&mut w, "ac\nb\nかな漢字\nxy\nz\n😀𠮷\n");
    let [left, right, backspace] =
        [KeyKind::Left, KeyKind::Right, KeyKind::Backspace].map(|kind| w.rig.kind(kind));

    // The browser fixture uses A, B, then A. Only the browser can verify focus.
    insert(&mut w, 0);
    w.click(left);
    insert(&mut w, 1);
    w.click(left);
    w.click(left);
    insert(&mut w, 2);

    insert(&mut w, 3);
    w.click(backspace);
    insert(&mut w, 4);

    for _ in 0..3 {
        w.click(right);
    }
    insert(&mut w, 5);

    assert_eq!(
        w.rig.sink(),
        [
            Text("ac".into()),
            Stroke(Key::Left.into()),
            Text("b".into()),
            Stroke(Key::Left.into()),
            Stroke(Key::Left.into()),
            Text("かな漢字".into()),
            Text("xy".into()),
            Stroke(Key::Backspace.into()),
            Text("z".into()),
            Stroke(Key::Right.into()),
            Stroke(Key::Right.into()),
            Stroke(Key::Right.into()),
            Text("😀𠮷".into()),
        ]
    );
}
