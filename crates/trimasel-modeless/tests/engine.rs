//! `ModelessEngine`: the no-mode-switch layer behind the `ConversionEngine`
//! trait, as the keyboard overlay and the local protocol server use it.

mod fake;

use fake::FakeEngine;
use trimasel_conversion::{
    ConversionEngine, ConversionState, EngineAction, EngineError, FieldHint, Key, KeyStroke,
    SessionHandle,
};
use trimasel_modeless::{
    Language, MIXED_CANDIDATE, ModelessControl, ModelessEngine, OverrideStore, RAW_ASCII_CANDIDATE,
    TokenLanguage,
};

type Engine = ModelessEngine<FakeEngine>;

fn engine() -> (Engine, FakeEngine) {
    let fake = FakeEngine::default();
    (
        ModelessEngine::new(fake.clone(), OverrideStore::in_memory()),
        fake,
    )
}

/// Types `text` key by key and returns the committed text and last state.
fn type_keys(e: &mut Engine, s: SessionHandle, text: &str) -> (String, ConversionState) {
    let mut committed = String::new();
    let mut last = ConversionState::default();
    for ch in text.chars() {
        let stroke = match ch {
            ' ' => KeyStroke::plain(Key::Space),
            '\n' => KeyStroke::plain(Key::Enter),
            c if c.is_ascii_uppercase() => KeyStroke::shifted(Key::Char(c)),
            c => KeyStroke::plain(Key::Char(c)),
        };
        last = e.send_key(s, stroke).unwrap();
        committed.extend(last.committed.iter().map(String::as_str));
    }
    (committed, last)
}

fn texts(state: &ConversionState) -> Vec<&str> {
    state
        .candidates
        .iter()
        .flat_map(|l| l.candidates.iter().map(|c| c.text.as_str()))
        .collect()
}

#[test]
fn keys_decide_the_language_without_a_mode() {
    let (mut e, _) = engine();
    let s = e.create_session().unwrap();
    let (_, state) = type_keys(&mut e, s, "hello");
    assert_eq!(state.preedit.text(), "hello");
    assert_eq!(e.control().word_language(), Some(TokenLanguage::English));
    // The typed keys come first; the Japanese reading stays one press away.
    let list = state.candidates.as_ref().unwrap();
    assert_eq!(list.candidates[0].id, RAW_ASCII_CANDIDATE);
    assert_eq!(list.focused, Some(0));
    assert_eq!(list.total, list.candidates.len());
    let state = e.send_key(s, KeyStroke::plain(Key::Space)).unwrap();
    assert_eq!(state.committed.as_deref(), Some("hello "));
    assert!(state.is_idle());
    assert_eq!(e.control().word_language(), None);

    let (_, state) = type_keys(&mut e, s, "kyouha");
    assert_eq!(state.preedit.text(), "きょうは");
    assert_eq!(e.control().word_language(), Some(TokenLanguage::Japanese));
    let state = e.send_action(s, EngineAction::Convert).unwrap();
    assert_eq!(texts(&state)[0], "今日は");
    assert!(state.preedit.focused_segment().is_some());
}

#[test]
fn the_override_key_flips_both_ways_and_the_choice_is_learned() {
    let fake = FakeEngine::default();
    let store = OverrideStore::in_memory();
    let mut e = ModelessEngine::new(fake.clone(), store.clone());
    let s = e.create_session().unwrap();
    type_keys(&mut e, s, "make");
    assert_eq!(e.control().word_language(), Some(TokenLanguage::Japanese));

    let state = e
        .send_action(s, EngineAction::TransliterateHalfAscii)
        .unwrap();
    assert_eq!(state.preedit.text(), "make");
    assert_eq!(e.control().word_language(), Some(TokenLanguage::English));
    let state = e
        .send_action(s, EngineAction::TransliterateHalfAscii)
        .unwrap();
    assert_eq!(state.preedit.text(), "まけ");
    let state = e
        .send_action(s, EngineAction::TransliterateHalfAscii)
        .unwrap();
    assert_eq!(state.preedit.text(), "make");

    let state = e.send_key(s, KeyStroke::plain(Key::Space)).unwrap();
    assert_eq!(state.committed.as_deref(), Some("make "));
    // The store handle given to the layer is the one that learned.
    assert_eq!(store.get("make").map(|x| x.prefer), Some(Language::English));

    // Another layer over the same engine and store (the local protocol
    // server's side) sees the choice at once.
    let mut other = ModelessEngine::new(fake, store.clone());
    let t = other.create_session().unwrap();
    let (_, state) = type_keys(&mut other, t, "make");
    assert_eq!(state.preedit.text(), "make");
    assert_eq!(
        other.control().word_language(),
        Some(TokenLanguage::English)
    );
}

#[test]
fn picking_a_candidate_commits_it_and_learns_the_other_language() {
    let fake = FakeEngine::default();
    let store = OverrideStore::in_memory();
    let mut e = ModelessEngine::new(fake, store.clone());
    let s = e.create_session().unwrap();
    let (_, state) = type_keys(&mut e, s, "ame ");
    let second = state
        .candidates
        .as_ref()
        .unwrap()
        .candidates
        .iter()
        .find(|c| c.text == "飴")
        .unwrap()
        .id;
    let state = e
        .send_action(s, EngineAction::SelectCandidate(second))
        .unwrap();
    assert_eq!(state.committed.as_deref(), Some("飴"));
    assert!(state.is_idle());
    assert!(store.is_empty(), "an ordinary choice teaches nothing");

    let (_, state) = type_keys(&mut e, s, "kyouhagithub");
    assert_eq!(texts(&state)[0], "きょうはgithub");
    let state = e.commit_candidate(s, MIXED_CANDIDATE).unwrap();
    assert_eq!(state.committed.as_deref(), Some("きょうはgithub"));
    assert!(store.is_empty(), "the mixed reading teaches nothing");
    // The word can change after the entry was shown.
    type_keys(&mut e, s, "kyouha");
    let state = e.commit_candidate(s, MIXED_CANDIDATE).unwrap();
    assert_eq!(state.committed.as_deref(), Some("きょうは"));

    type_keys(&mut e, s, "kyouha ");
    let state = e.commit_candidate(s, RAW_ASCII_CANDIDATE).unwrap();
    assert_eq!(state.committed.as_deref(), Some("kyouha"));
    assert!(state.consumed);
    assert_eq!(
        store.get("kyouha").map(|x| x.prefer),
        Some(Language::English)
    );
}

#[test]
fn revert_discards_the_draft_and_submit_commits_it() {
    let (mut e, _) = engine();
    let s = e.create_session().unwrap();
    type_keys(&mut e, s, "kyouha");
    let state = e.revert(s).unwrap();
    assert!(state.is_idle());
    assert_eq!(state.committed, None);

    type_keys(&mut e, s, "kyouha");
    let state = e.send_action(s, EngineAction::Submit).unwrap();
    assert_eq!(state.committed.as_deref(), Some("きょうは"));
    // Nothing composed: the action is done, with nothing to commit.
    let state = e.send_action(s, EngineAction::Submit).unwrap();
    assert!(state.consumed);
    assert_eq!(state.committed, None);
    // `Enter` as a key with nothing composed belongs to the target field.
    let state = e.send_key(s, KeyStroke::plain(Key::Enter)).unwrap();
    assert!(!state.consumed);
}

#[test]
fn the_private_switch_keeps_keys_away_from_the_engine_and_the_store() {
    let dir = fake::temp_dir("engine-private");
    let path = dir.join("overrides.json");
    let fake = FakeEngine::default();
    let control = ModelessControl::new();
    let mut e = ModelessEngine::with_control(
        fake.clone(),
        OverrideStore::open(&path).unwrap(),
        control.clone(),
    );
    let s = e.create_session().unwrap();
    type_keys(&mut e, s, "kyou");
    let before = fake.log.lock().unwrap().text_calls();

    control.set_private(true);
    // Turning it on discards the draft with the next key; the key is typed
    // as it is.
    let (committed, state) = type_keys(&mut e, s, "himitu no ");
    assert_eq!(committed, "himitu no ");
    assert!(state.is_idle());
    let log = fake.log.lock().unwrap();
    assert_eq!(
        log.keys.len() + log.contexts.len(),
        before,
        "no key and no context reached the engine"
    );
    drop(log);
    assert_eq!(e.store().writes(), 0);
    assert!(!path.exists());
    // A session opened while the switch is on starts private.
    let t = e.create_session().unwrap();
    let (committed, _) = type_keys(&mut e, t, "ab");
    assert_eq!(committed, "ab");

    control.set_private(false);
    let (_, state) = type_keys(&mut e, s, "kyouha");
    assert_eq!(state.preedit.text(), "きょうは");
}

#[test]
fn the_field_hint_reaches_the_language_decision() {
    let (mut e, fake) = engine();
    let s = e.create_session().unwrap();
    e.set_field_hint(s, FieldHint::AsciiPreferred).unwrap();
    let (_, state) = type_keys(&mut e, s, "kyouha");
    assert_eq!(state.preedit.text(), "kyouha", "English is preferred");
    // Japanese stays one press away.
    let state = e
        .send_action(s, EngineAction::TransliterateHalfAscii)
        .unwrap();
    assert_eq!(state.preedit.text(), "きょうは");
    e.revert(s).unwrap();

    let before = fake.log.lock().unwrap().text_calls();
    e.set_field_hint(s, FieldHint::Password).unwrap();
    e.set_context(s, "secret before", "").unwrap();
    let (committed, _) = type_keys(&mut e, s, "pass");
    assert_eq!(committed, "pass");
    assert_eq!(fake.log.lock().unwrap().text_calls(), before);
}

#[test]
fn sessions_keep_separate_drafts_and_unknown_sessions_are_refused() {
    let (mut e, _) = engine();
    let a = e.create_session().unwrap();
    let b = e.create_session().unwrap();
    type_keys(&mut e, a, "kyou");
    let (_, state) = type_keys(&mut e, b, "ame");
    assert_eq!(state.preedit.text(), "あめ");
    let (_, state) = type_keys(&mut e, a, "ha");
    assert_eq!(state.preedit.text(), "きょうは");
    e.delete_session(b).unwrap();
    assert_eq!(
        e.send_key(b, KeyStroke::plain(Key::Char('a'))),
        Err(EngineError::UnknownSession(b))
    );
    assert_eq!(e.delete_session(b), Err(EngineError::UnknownSession(b)));
    assert_eq!(e.next_async_delay(b), None);
}

#[test]
fn a_delivered_key_changes_only_the_context_of_its_own_session() {
    let (mut e, _) = engine();
    let [edited, other] = [(); 2].map(|()| e.create_session().unwrap());
    let backspace = KeyStroke::plain(Key::Backspace);
    for s in [edited, other] {
        type_keys(&mut e, s, "hello ");
    }
    for _ in "hello ".chars() {
        assert!(!e.send_key(edited, backspace).unwrap().consumed);
        e.key_delivered(edited, backspace).unwrap();
    }
    for (s, language) in [
        (edited, TokenLanguage::Japanese),
        (other, TokenLanguage::English),
    ] {
        type_keys(&mut e, s, "no");
        assert_eq!(e.control().word_language(), Some(language));
    }
    e.delete_session(edited).unwrap();
    assert!(matches!(
        e.key_delivered(edited, backspace),
        Err(EngineError::UnknownSession(_))
    ));
}

#[test]
fn discarded_text_changes_only_the_context_of_its_own_session() {
    let (mut e, _) = engine();
    let [refused, other] = [(); 2].map(|()| e.create_session().unwrap());
    for s in [refused, other] {
        type_keys(&mut e, s, "hello ");
    }
    e.text_discarded(refused, "hello ").unwrap();
    for (s, language) in [
        (refused, TokenLanguage::Japanese),
        (other, TokenLanguage::English),
    ] {
        type_keys(&mut e, s, "no");
        assert_eq!(e.control().word_language(), Some(language));
    }
    e.delete_session(refused).unwrap();
    assert!(matches!(
        e.text_discarded(refused, "hello "),
        Err(EngineError::UnknownSession(_))
    ));
}

#[test]
fn closing_a_session_clears_only_its_own_word_language() {
    let (mut e, _) = engine();
    let control = e.control();
    let mut other =
        ModelessEngine::with_control(FakeEngine::default(), e.store().clone(), control.clone());
    let a = e.create_session().unwrap();
    let b = other.create_session().unwrap();
    let idle = other.create_session().unwrap();
    type_keys(&mut e, a, "hello");
    type_keys(&mut other, b, "kyouha");

    e.delete_session(a).unwrap();
    e.stop();
    assert_eq!(control.word_language(), Some(TokenLanguage::Japanese));
    other.delete_session(b).unwrap();
    assert_eq!(control.word_language(), None);

    type_keys(&mut other, idle, "hello");
    assert_eq!(control.word_language(), Some(TokenLanguage::English));
    other.stop();
    assert_eq!(control.word_language(), None);
}

#[test]
fn stopping_releases_active_and_unused_sessions_across_restart() {
    let (mut e, _) = engine();
    let active = e.create_session().unwrap();
    let unused = e.create_session().unwrap();
    e.set_context(active, "before", "after").unwrap();
    type_keys(&mut e, active, "kyouha");

    e.stop();
    e.start().unwrap();
    let fresh = e.create_session().unwrap();
    for old in [active, unused] {
        assert_eq!(
            e.send_key(old, KeyStroke::plain(Key::Char('a'))),
            Err(EngineError::UnknownSession(old))
        );
        assert_eq!(e.delete_session(old), Err(EngineError::UnknownSession(old)));
    }
    assert_eq!(type_keys(&mut e, fresh, "ame").1.preedit.text(), "あめ");
}

#[test]
fn clearing_learning_deletes_the_store_and_the_engine_history() {
    let dir = fake::temp_dir("engine-clear");
    let path = dir.join("overrides.json");
    let fake = FakeEngine::default();
    let mut e = ModelessEngine::new(fake.clone(), OverrideStore::open(&path).unwrap());
    let s = e.create_session().unwrap();
    type_keys(&mut e, s, "make");
    e.send_action(s, EngineAction::TransliterateHalfAscii)
        .unwrap();
    e.send_key(s, KeyStroke::plain(Key::Enter)).unwrap();
    assert!(path.is_file());

    e.clear_user_history().unwrap();
    assert!(!path.exists());
    assert!(e.store().is_empty());
    assert_eq!(fake.log.lock().unwrap().clears, 1);

    // When the engine cannot clear its part, the caller is told.
    fake.up.store(false, std::sync::atomic::Ordering::SeqCst);
    let report = e.clear_learning_history();
    assert!(report.overrides.is_ok());
    assert!(report.engine.is_err());
    assert!(!report.is_complete());
    assert!(e.clear_user_history().is_err());
}

#[test]
fn clearing_learning_deletes_a_store_file_that_could_not_be_read() {
    let dir = fake::temp_dir("engine-clear-damaged");
    let path = dir.join("overrides.json");
    std::fs::write(&path, "not json").unwrap();
    // What `trimasel.exe` does when it cannot read the file at startup.
    let store =
        OverrideStore::open(&path).unwrap_or_else(|_| OverrideStore::in_memory_instead_of(&path));
    let fake = FakeEngine::default();
    let mut e = ModelessEngine::new(fake.clone(), store);
    let s = e.create_session().unwrap();
    type_keys(&mut e, s, "make");
    e.send_action(s, EngineAction::TransliterateHalfAscii)
        .unwrap();
    e.send_key(s, KeyStroke::plain(Key::Enter)).unwrap();
    assert!(!e.store().is_empty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "not json");

    e.clear_user_history().unwrap();
    assert!(!path.exists());
    assert!(e.store().is_empty());
    assert_eq!(fake.log.lock().unwrap().clears, 1);
}
