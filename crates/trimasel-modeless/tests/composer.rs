//! Scenario tests of `ModelessComposer` over a fake engine (Issue #8
//! acceptance criteria 1-4).

mod fake;

use std::time::Duration;

use fake::FakeEngine;
use trimasel_conversion::{ConversionEngine, Key, KeyStroke, ResilientEngine, RestartPolicy};
use trimasel_modeless::{
    ComposerConfig, ComposerState, FieldHint, Language, ModelessComposer, OverrideStore, Reason,
    TokenLanguage, ViewCandidateId,
};

type Composer = ModelessComposer<FakeEngine>;

fn composer() -> (Composer, FakeEngine) {
    let engine = FakeEngine::default();
    (
        ModelessComposer::new(engine.clone(), OverrideStore::in_memory()),
        engine,
    )
}

/// Types `text` key by key (uppercase letters with Shift) and returns the
/// text committed along the way plus the last state.
fn type_keys<E: ConversionEngine>(
    c: &mut ModelessComposer<E>,
    text: &str,
) -> (String, ComposerState) {
    let mut committed = String::new();
    let mut last = c.state();
    for ch in text.chars() {
        let stroke = match ch {
            ' ' => KeyStroke::plain(Key::Space),
            '\n' => KeyStroke::plain(Key::Enter),
            c if c.is_ascii_uppercase() => KeyStroke::shifted(Key::Char(c)),
            c => KeyStroke::plain(Key::Char(c)),
        };
        last = c.key(stroke).unwrap();
        committed.extend(last.committed.iter().map(String::as_str));
    }
    (committed, last)
}

fn press<E: ConversionEngine>(c: &mut ModelessComposer<E>, key: Key) -> ComposerState {
    c.key(KeyStroke::plain(key)).unwrap()
}

#[test]
fn english_word_and_space_commit_ascii_with_a_space() {
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "hello");
    assert_eq!(st.language, Some(TokenLanguage::English));
    assert_eq!(st.preedit.text(), "hello");
    assert_eq!(st.candidates[0].id, ViewCandidateId::RawAscii);
    // The Japanese reading stays one press away.
    assert!(
        st.candidates
            .iter()
            .any(|x| x.language == Language::Japanese)
    );
    let st = press(&mut c, Key::Space);
    assert_eq!(st.committed.as_deref(), Some("hello "));
    assert!(st.is_idle());
}

#[test]
fn kana_keys_keep_the_reading_through_edits_conversion_and_cancel() {
    let (mut c, _) = composer();
    for hint in [FieldHint::Chat, FieldHint::AsciiPreferred] {
        c.set_field_hint(hint).unwrap();
        let (sent, state) = type_keys(&mut c, "がっぴゅ");
        assert!(sent.is_empty());
        assert_eq!(state.preedit.text(), "がっぴゅ");
        assert_eq!(state.language, Some(TokenLanguage::Japanese));
        assert_eq!(press(&mut c, Key::Backspace).preedit.text(), "がっぴ");
        let cancelled = c.revert().unwrap();
        assert!(cancelled.is_idle());
        assert!(cancelled.committed.is_none());

        let (sent, converted) = type_keys(&mut c, "きょうは ");
        assert!(sent.is_empty());
        assert_eq!(converted.preedit.text(), "今日は");
        assert!(
            converted
                .candidates
                .iter()
                .all(|v| v.language == Language::Japanese)
        );
        assert_eq!(press(&mut c, Key::Escape).preedit.text(), "きょうは");
        let _ = press(&mut c, Key::Space);
        assert_eq!(
            press(&mut c, Key::Enter).committed.as_deref(),
            Some("今日は")
        );
        let (_, state) = type_keys(&mut c, "ぴゅー ");
        assert_eq!(state.preedit.text(), "ぴゅー");
        let choice = &state.candidates[0];
        assert_eq!(choice.language, Language::Japanese);
        assert_eq!(
            c.select(choice.id).unwrap().committed.as_deref(),
            Some("ぴゅー")
        );
        assert!(c.store().is_empty());
    }
}

#[test]
fn japanese_word_converts_with_ascii_one_press_away() {
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "kyouha");
    assert_eq!(st.language, Some(TokenLanguage::Japanese));
    assert_eq!(st.preedit.text(), "きょうは");
    assert!(
        st.candidates
            .iter()
            .any(|x| x.id == ViewCandidateId::RawAscii)
    );
    let st = press(&mut c, Key::Space);
    assert_eq!(st.candidates[0].text, "今日は");
    assert_eq!(st.candidates[1].id, ViewCandidateId::RawAscii);
    assert_eq!(st.candidates[1].text, "kyouha");
    let st = press(&mut c, Key::Enter);
    assert_eq!(st.committed.as_deref(), Some("今日は"));
}

#[test]
fn zero_resize_preserves_the_composition_without_an_engine_action() {
    let (mut c, engine) = composer();
    type_keys(&mut c, "kyouha");
    let before = press(&mut c, Key::Space);
    let calls = engine.log.lock().unwrap().text_calls();
    let after = c.resize_segment(0).unwrap();
    assert_eq!(engine.log.lock().unwrap().text_calls(), calls);
    assert_eq!(after.preedit, before.preedit);
    assert_eq!(after.candidates, before.candidates);
    assert!(after.committed.is_none());
    assert_eq!(
        press(&mut c, Key::Enter).committed.as_deref(),
        Some("今日は")
    );
}

#[test]
fn continuous_mixed_sentence_needs_no_mode_switch() {
    let (mut c, engine) = composer();
    let (committed, st) = type_keys(&mut c, "vrchatdeworldnihairu");
    assert!(committed.is_empty(), "nothing is committed while typing");
    // `vrchat` was split off while typing; the engine composes the rest.
    assert_eq!(st.preedit.segments[0].text, "vrchat");
    assert_eq!(st.preedit.text(), "vrchatでworldにはいる");
    let st = press(&mut c, Key::Space);
    assert_eq!(st.preedit.text(), "vrchatでworldに入る");
    let st = press(&mut c, Key::Enter);
    assert_eq!(st.committed.as_deref(), Some("vrchatでworldに入る"));
    assert!(engine.log.lock().unwrap().sessions_created == 1);
}

#[test]
fn mixed_preedit_and_candidate_keep_the_japanese_comma() {
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "githubno、");
    assert_eq!(st.preedit.text(), "githubの、");
    assert_eq!(st.candidates[0].text, "githubの、");
    assert_eq!(st.candidates[1].text, "githubno、");
}

#[test]
fn a_wave_dash_stays_in_the_japanese_word() {
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "e~to");
    assert_eq!(st.preedit.text(), "え～と");
    assert_eq!(st.candidates[1].text, "e~to");
    // Backspace takes back a syllable, then the dash.
    assert_eq!(press(&mut c, Key::Backspace).preedit.text(), "え～");
    assert_eq!(press(&mut c, Key::Backspace).preedit.text(), "え");
    let (_, st) = type_keys(&mut c, "~\n");
    assert_eq!(st.committed.as_deref(), Some("え～"));

    let (_, st) = type_keys(&mut c, "githubdesu~");
    assert_eq!(st.preedit.text(), "githubです～");
    assert_eq!(
        press(&mut c, Key::Enter).committed.as_deref(),
        Some("githubです～")
    );
    // It never splits the word, so `英 / あ` acts on all of it.
    c.set_context("ok ", "");
    let (_, st) = type_keys(&mut c, "so~desune");
    assert_eq!(st.preedit.text(), "そ～ですね");
    assert_eq!(c.toggle_language().unwrap().preedit.text(), "so~desune");
    c.revert().unwrap();
    // The dash does not hide the language of the word before it.
    for (context, language) in [
        ("hello~ ", TokenLanguage::English),
        ("すごい〜 ", TokenLanguage::Japanese),
        ("すごい～ ", TokenLanguage::Japanese),
    ] {
        c.set_context(context, "");
        let (_, st) = type_keys(&mut c, "no");
        assert_eq!(st.language, Some(language), "{context}");
        c.revert().unwrap();
    }
}

#[test]
fn everyday_loanwords_with_wi_are_typed_as_japanese() {
    for (typed, expected) in [
        ("harowinno", "はろうぃんの"),
        ("windou", "うぃんどう"),
        ("wirusu", "うぃるす"),
        ("wisuki-", "うぃすきー"),
        ("vrchatdeharowinda", "vrchatではろうぃんだ"),
        ("wifiga", "wifiが"),
        ("window", "window"),
        ("wink", "wink"),
        ("showing", "showing"),
        ("wi", "wi"),
    ] {
        let (mut c, _) = composer();
        let (mut out, _) = type_keys(&mut c, typed);
        out.push_str(&press(&mut c, Key::Enter).committed.unwrap_or_default());
        assert_eq!(out, expected, "{typed}");
    }

    // The word does not turn into English and back while you type it.
    let (mut c, _) = composer();
    for (key, shown) in [
        ("har", "はr"),
        ("o", "はろ"),
        ("w", "はろw"),
        ("i", "はろうぃ"),
        ("n", "はろうぃn"),
    ] {
        assert_eq!(type_keys(&mut c, key).1.preedit.text(), shown);
    }
    press(&mut c, Key::Backspace);
    assert_eq!(press(&mut c, Key::Backspace).preedit.text(), "はろ");
}

#[test]
fn quoted_mixed_preedit_keeps_the_raw_alternative() {
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "「githubno」");
    assert_eq!(st.preedit.text(), "「githubの」");
    assert_eq!(st.candidates[0].text, "「githubの」");
    assert_eq!(st.candidates[1].text, "「githubno」");
}

#[test]
fn english_word_before_a_particle_is_split_off() {
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "githubnoprwomiru");
    assert_eq!(st.preedit.segments[0].text, "github");
    let (committed, _) = type_keys(&mut c, " \n");
    assert_eq!(committed, "githubのprを見る");
    let (committed, _) = type_keys(&mut c, "okwakatta \n");
    assert_eq!(committed, "ok分かった");
}

/// Types `keys` in a new composer, presses `Enter`, and returns all the text.
fn typed_and_entered(keys: &str) -> String {
    let (mut c, _) = composer();
    let (mut out, _) = type_keys(&mut c, keys);
    out.push_str(&press(&mut c, Key::Enter).committed.unwrap_or_default());
    out
}

#[test]
fn everyday_english_words_are_not_cut_into_kana() {
    for word in [
        "unknown",
        "definitely",
        "monday",
        "baby",
        "beautiful",
        "different",
        "question",
        "information",
        "language",
        "history",
        "continue",
        "delete",
        "design",
        "return",
        "report",
        "reset",
        "monitor",
        "notification",
        "messages",
        "features",
        "finished",
        "changing",
        "premium",
        "pre-release",
        // Endings that are not in the list follow the listed word.
        "continued",
        "conditions",
        "extensions",
        "resources",
    ] {
        assert_eq!(typed_and_entered(word), word);
    }
}

#[test]
fn everyday_english_words_split_from_the_japanese_around_them() {
    for (typed, expected) in [
        ("unknownno", "unknownの"),
        ("tuesdayni", "tuesdayに"),
        ("deletesuru", "deleteする"),
        ("requestshita", "requestした"),
        ("resetshitai", "resetしたい"),
        ("monitorwo", "monitorを"),
        ("voicega", "voiceが"),
        ("screenshotwo", "screenshotを"),
        ("offlinede", "offlineで"),
        ("batteryno", "batteryの"),
        ("robotga", "robotが"),
        ("anohistory", "あのhistory"),
        ("atarashiidesignwo", "あたらしいdesignを"),
        // The list has no `continues`, `continued`, or `extensions`: they
        // would take the first letter of the Japanese.
        ("continuesuru", "continueする"),
        ("continuedesu", "continueです"),
        ("extensionshita", "extensionした"),
        ("resourcesuru", "resourceする"),
    ] {
        assert_eq!(typed_and_entered(typed), expected, "{typed}");
    }
}

#[test]
fn everyday_english_words_take_nothing_from_the_japanese_before_them() {
    for (typed, expected) in [
        // `request`, `reset`, and `research` are in the list too.
        ("orequestda", "おれquestだ"),
        ("korequestno", "これquestの"),
        ("demo,soresetshite", "でも、それsetして"),
        ("karesearch", "かれsearch"),
        // Without a pronoun, the longer word wins.
        ("requestda", "requestだ"),
        ("norequest", "のrequest"),
        ("anorequest", "あのrequest"),
        ("korestore", "こrestore"),
        // `alive` is not in the list.
        ("sukinalive", "すきなlive"),
    ] {
        assert_eq!(typed_and_entered(typed), expected, "{typed}");
    }
    // `suit` is not in the list: it would flash up in every `suita`.
    let (mut c, _) = composer();
    assert_eq!(type_keys(&mut c, "suit").1.preedit.text(), "すいt");
}

#[test]
fn english_words_joined_by_a_hyphen_stay_as_typed() {
    // Nothing must be split off while the last word is on its way.
    for typed in [
        "friend-only",
        "hello-world",
        "check-in",
        "real-time",
        "file-name.txt",
        "user-profile",
        "up-and-running",
        "face-to-face",
        "Check-In",
    ] {
        let (mut c, _) = composer();
        let (_, st) = type_keys(&mut c, &format!("{typed}\n"));
        assert_eq!(st.committed.as_deref(), Some(typed));
    }
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "friend-onlydesu");
    assert_eq!(st.preedit.text(), "friend-onlyです");
    c.revert().unwrap();
    // Japanese is still split off, so `Backspace` takes back a syllable.
    for (typed, shown) in [
        ("ok-desu", "okーで"),
        ("githubsa-ba", "githubさー"),
        ("friend-onlyge-mu", "friend-onlyげー"),
    ] {
        type_keys(&mut c, typed);
        assert_eq!(press(&mut c, Key::Backspace).preedit.text(), shown);
        c.revert().unwrap();
    }
    // Without a second English word, `-` still draws the sound out.
    for (typed, shown) in [
        ("ok-", "okー"),
        ("ok-desu", "okーです"),
        ("githubsa-ba-", "githubさーばー"),
    ] {
        let (mut c, _) = composer();
        let (_, st) = type_keys(&mut c, &format!("{typed}\n"));
        assert_eq!(st.committed.as_deref(), Some(shown));
    }
}

#[test]
fn urls_identifiers_uppercase_and_numbers_stay_ascii() {
    let (mut c, _) = composer();
    for (input, expected) in [
        ("https://example.com/a?b=1\n", "https://example.com/a?b=1"),
        ("foo_bar \n", "foo_bar "),
        ("camelCase \n", "camelCase "),
        ("@kein5 \n", "@kein5 "),
        ("#vrchat \n", "#vrchat "),
        ("Discord ", "Discord "),
        ("VRChat ", "VRChat "),
        ("123 ", "123 "),
        ("5min ", "5min "),
        ("1.5min ", "1.5min "),
        ("ok,5min ", "ok,5min "),
        ("v1.2.3 ", "v1.2.3 "),
    ] {
        let (committed, st) = type_keys(&mut c, input);
        assert_eq!(committed, expected, "{input:?}");
        assert!(st.is_idle(), "{input:?}");
    }
    // A number followed by romaji is a Japanese counter: `Space` converts it.
    for input in [
        "3ji",
        "1,000en",
        "1.5jikan",
        "5minami",
        "1,234.56en",
        "ashita9jini",
        "10ji20pun",
        "3ji,ikou",
        "hai.3ji",
        "10:30kara",
        "ashitano21:00kara",
        "50%kurai",
    ] {
        let (mut c, engine) = composer();
        let (_, st) = type_keys(&mut c, input);
        assert_eq!(st.language, Some(TokenLanguage::Japanese), "{input}");
        assert_eq!(press(&mut c, Key::Space).committed, None, "{input}");
        assert_eq!(
            engine.log.lock().unwrap().actions.last(),
            Some(&trimasel_conversion::EngineAction::Convert),
            "{input}"
        );
    }
}

#[test]
fn ambiguous_words_follow_the_word_before_context_punctuation() {
    for (context, expected) in [
        ("hello, ", TokenLanguage::English),
        ("「hello」 ", TokenLanguage::English),
        ("“hello” ", TokenLanguage::English),
        ("‘hello’ ", TokenLanguage::English),
        ("こんにちは。 ", TokenLanguage::Japanese),
        ("... ", TokenLanguage::Japanese),
    ] {
        let (mut c, engine) = composer();
        c.set_context(context, "");
        let (_, st) = type_keys(&mut c, "no");
        assert_eq!(st.language, Some(expected), "{context}");
        let log = engine.log.lock().unwrap();
        assert_eq!(log.contexts.last().map(|(p, _)| p.as_str()), Some(context));
    }
}

#[test]
fn english_phrases_flow_word_by_word() {
    let (mut c, _) = composer();
    // `me` and `go` are ambiguous; after an English word they stay English.
    let (committed, _) = type_keys(&mut c, "let me go home ");
    assert_eq!(committed, "let me go home ");
    // At the start of a message `no` reads as Japanese.
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "no");
    assert_eq!(st.language, Some(TokenLanguage::Japanese));
}

#[test]
fn toggle_flips_immediately_and_is_remembered_across_restarts() {
    let dir = fake::temp_dir("toggle");
    let path = dir.join("profile").join("overrides.json");
    let engine = FakeEngine::default();
    let mut c = ModelessComposer::new(engine.clone(), OverrideStore::open(&path).unwrap());

    let (_, st) = type_keys(&mut c, "make");
    assert_eq!(st.language, Some(TokenLanguage::Japanese));
    let st = c.toggle_language().unwrap();
    assert_eq!(st.language, Some(TokenLanguage::English));
    assert_eq!(st.reason, Some(Reason::Manual));
    assert_eq!(st.preedit.text(), "make");
    let st = press(&mut c, Key::Space);
    assert_eq!(st.committed.as_deref(), Some("make "));
    assert!(
        path.is_file(),
        "the choice is saved when the token is committed"
    );

    // A new composer (TRIMASEL restarted) reads the choice back.
    drop(c);
    let mut c = ModelessComposer::new(engine, OverrideStore::open(&path).unwrap());
    let (_, st) = type_keys(&mut c, "make");
    assert_eq!(st.language, Some(TokenLanguage::English));
    assert_eq!(st.reason, Some(Reason::Learned));

    // Flipping back to the default forgets the entry again.
    c.toggle_language().unwrap();
    press(&mut c, Key::Enter);
    assert!(c.store().is_empty());
}

#[test]
fn choosing_the_default_again_retries_a_failed_removal() {
    let dir = fake::temp_dir("retry-default");
    let path = dir.join("overrides.json");
    let tmp = dir.join("overrides.json.tmp");
    let mut c = ModelessComposer::new(FakeEngine::default(), OverrideStore::open(&path).unwrap());
    type_keys(&mut c, "make");
    c.toggle_language().unwrap();
    press(&mut c, Key::Enter);

    std::fs::create_dir(&tmp).unwrap();
    let mut c = ModelessComposer::new(FakeEngine::default(), OverrideStore::open(&path).unwrap());
    assert_eq!(type_keys(&mut c, "make").1.reason, Some(Reason::Learned));
    c.toggle_language().unwrap();
    press(&mut c, Key::Enter);
    assert!(c.take_storage_error().is_some());
    assert!(c.store().is_empty());
    assert!(OverrideStore::open(&path).unwrap().get("make").is_some());

    std::fs::remove_dir(&tmp).unwrap();
    let mut c = ModelessComposer::new(FakeEngine::default(), c.store().clone());
    type_keys(&mut c, "make");
    c.toggle_language().unwrap();
    assert_eq!(
        c.toggle_language().unwrap().language,
        Some(TokenLanguage::Japanese)
    );
    press(&mut c, Key::Enter);
    assert!(c.take_storage_error().is_none());
    drop(c);
    assert!(OverrideStore::open(&path).unwrap().get("make").is_none());
}

#[test]
fn toggle_while_converting_returns_to_the_typed_word() {
    let (mut c, _) = composer();
    type_keys(&mut c, "kyouha ");
    let st = c.toggle_language().unwrap();
    assert_eq!(st.language, Some(TokenLanguage::English));
    assert_eq!(st.preedit.text(), "kyouha");
    let st = c.toggle_language().unwrap();
    assert_eq!(st.language, Some(TokenLanguage::Japanese));
    assert_eq!(st.preedit.text(), "きょうは");
}

#[test]
fn picking_the_other_language_candidate_is_learned() {
    let (mut c, _) = composer();
    type_keys(&mut c, "kyouha ");
    let st = c.select(ViewCandidateId::RawAscii).unwrap();
    assert_eq!(st.committed.as_deref(), Some("kyouha"));
    assert_eq!(
        c.store().get("kyouha").map(|e| e.prefer),
        Some(Language::English)
    );
    // Picking an ordinary Japanese candidate of a Japanese word learns
    // nothing new.
    let (mut c, _) = composer();
    type_keys(&mut c, "ame ");
    let st = c.state();
    let second = st.candidates.iter().find(|x| x.text == "飴").unwrap().id;
    let st = c.select(second).unwrap();
    assert_eq!(st.committed.as_deref(), Some("飴"));
    assert!(c.store().is_empty());
}

#[test]
fn picking_the_mixed_reading_commits_it_as_shown() {
    for (keys, preview, entry) in [
        ("kyouhagithub", "きょうはgithub", "きょうはgithub"),
        ("kyouhagithubde", "きょうはgithubで", "きょうはgithubで"),
        (
            "kyouhagithubka!",
            "きょうはgithubか！",
            "きょうはgithubか！",
        ),
        // Letters without a kana yet stay as they are. The entry already
        // finishes a last `n`; the preview waits for the next letter.
        ("kyouhagithubkak", "きょうはgithubかk", "きょうはgithubかk"),
        ("kyouhagithubkan", "きょうはgithubかn", "きょうはgithubかん"),
        // A syllable before an English word is over.
        ("sumimasengithub", "すみませんgithub", "すみませんgithub"),
        // Words split off while typing come before the entry's text.
        (
            "vrchatdeworldnihairu",
            "vrchatでworldにはいる",
            "でworldにはいる",
        ),
    ] {
        let (mut c, engine) = composer();
        let (_, st) = type_keys(&mut c, keys);
        assert_eq!(st.preedit.text(), preview);
        assert_eq!(st.candidates[0].id, ViewCandidateId::Mixed, "{keys}");
        assert_eq!(st.candidates[0].text, entry);
        let split = if keys.starts_with("vrchat") {
            "vrchat"
        } else {
            ""
        };
        let committed = format!("{split}{entry}");
        let st = c.select(ViewCandidateId::Mixed).unwrap();
        assert_eq!(st.committed.as_ref(), Some(&committed));
        assert!(st.is_idle() && st.candidates.is_empty());
        assert!(c.store().is_empty(), "nothing new was chosen");

        // The next word starts clean and follows the committed text.
        let (_, st) = type_keys(&mut c, "ame");
        assert_eq!(st.preedit.text(), "あめ", "{keys}");
        let log = engine.log.lock().unwrap();
        assert_eq!(log.contexts.last().unwrap().0, committed);
    }
}

#[test]
fn a_picked_mixed_reading_sets_the_language_of_the_next_word() {
    for (keys, language) in [
        ("kyouhagithub", TokenLanguage::English),
        ("kyouhagithubde", TokenLanguage::Japanese),
        // Finished, the last letter belongs to the English word.
        ("kyouhagithubs", TokenLanguage::English),
    ] {
        let (mut c, _) = composer();
        type_keys(&mut c, keys);
        c.select(ViewCandidateId::Mixed).unwrap();
        let (_, st) = type_keys(&mut c, " no");
        assert_eq!(st.language, Some(language), "{keys}");
    }
}

#[test]
fn a_refused_pick_keeps_the_word_and_teaches_nothing() {
    use std::sync::atomic::Ordering;
    let (mut c, engine) = composer();
    type_keys(&mut c, "kyouhagithub");
    engine.refuse_revert.store(true, Ordering::SeqCst);
    for id in [ViewCandidateId::RawAscii, ViewCandidateId::Mixed] {
        assert!(c.select(id).is_err());
        assert_eq!(c.state().preedit.text(), "きょうはgithub");
    }
    engine.refuse_revert.store(false, Ordering::SeqCst);
    let st = c.select(ViewCandidateId::Mixed).unwrap();
    assert_eq!(st.committed.as_deref(), Some("きょうはgithub"));
    assert!(c.store().is_empty());
    type_keys(&mut c, "ame");
    let log = engine.log.lock().unwrap();
    assert_eq!(log.contexts.last().unwrap().0, "きょうはgithub");
}

#[test]
fn enter_on_a_mixed_token_still_converts_the_earlier_japanese() {
    let (mut c, _) = composer();
    type_keys(&mut c, "kyouhagithubde");
    let st = press(&mut c, Key::Enter);
    assert_eq!(st.committed.as_deref(), Some("今日はgithubで"));
}

#[test]
fn clear_learning_history_restores_default_ranking() {
    let dir = fake::temp_dir("clear");
    let path = dir.join("profile").join("overrides.json");
    let engine = FakeEngine::default();
    let mut c = ModelessComposer::new(engine.clone(), OverrideStore::open(&path).unwrap());
    type_keys(&mut c, "make");
    c.toggle_language().unwrap();
    press(&mut c, Key::Enter);
    assert!(path.is_file());

    let report = c.clear_learning_history();
    assert!(report.is_complete(), "{report:?}");
    assert!(!path.exists(), "the file is deleted");
    assert!(c.store().is_empty());
    assert_eq!(engine.log.lock().unwrap().clears, 1, "Mozc history too");
    // A new message (no English word right before it).
    c.set_context("", "");
    let (_, st) = type_keys(&mut c, "make");
    assert_eq!(st.language, Some(TokenLanguage::Japanese));
    // Still empty after a restart.
    assert!(OverrideStore::open(&path).unwrap().is_empty());
}

#[test]
fn private_mode_sends_nothing_and_learns_nothing() {
    for private in [FieldHint::Password, FieldHint::Chat] {
        let dir = fake::temp_dir("private");
        let path = dir.join("overrides.json");
        let engine = FakeEngine::default();
        let mut c = ModelessComposer::new(engine.clone(), OverrideStore::open(&path).unwrap());
        if private == FieldHint::Password {
            c.set_field_hint(FieldHint::Password).unwrap();
        } else {
            c.set_private(true).unwrap();
        }
        c.set_context("my secret context", "");
        let (committed, st) = type_keys(&mut c, "Secret pass1 kyouha\n");
        assert!(st.private);
        // Keys arrive as typed; Enter is left to the field.
        assert_eq!(committed, "Secret pass1 kyouha");
        assert!(!st.consumed);
        assert!(c.toggle_language().unwrap().candidates.is_empty());
        let st = press(&mut c, Key::Backspace);
        assert!(!st.consumed);

        let log = engine.log.lock().unwrap();
        assert_eq!(log.text_calls(), 0, "zero keystrokes reach conversion");
        assert_eq!(log.sessions_created, 0);
        assert_eq!(c.store().writes(), 0, "zero writes to learning storage");
        assert!(!path.exists());
    }
}

#[test]
fn ascii_only_leaves_non_ascii_unhandled_but_urls_accept_it() {
    let (mut c, engine) = composer();
    c.set_field_hint(FieldHint::AsciiOnly).unwrap();
    for ch in ['あ', 'Ａ', '🦀', '\u{7f}'] {
        let state = press(&mut c, Key::Char(ch));
        assert_eq!(state.committed, None, "{ch:?}");
        assert!(!state.consumed);
    }
    assert_eq!(type_keys(&mut c, " !A~").0, " !A~");
    c.set_field_hint(FieldHint::Url).unwrap();
    assert_eq!(type_keys(&mut c, "例.jp").0, "例.jp");
    assert_eq!(engine.log.lock().unwrap().text_calls(), 0);
}

#[test]
fn ascii_only_and_url_fields_type_directly() {
    for hint in [FieldHint::AsciiOnly, FieldHint::Url] {
        let (mut c, engine) = composer();
        c.set_field_hint(hint).unwrap();
        let (committed, _) = type_keys(&mut c, "kyouha example");
        assert_eq!(committed, "kyouha example");
        assert_eq!(engine.log.lock().unwrap().text_calls(), 0);
    }
    // `ascii_preferred` keeps composition with English first.
    let (mut c, _) = composer();
    c.set_field_hint(FieldHint::AsciiPreferred).unwrap();
    let (_, st) = type_keys(&mut c, "kyouha");
    assert_eq!(st.language, Some(TokenLanguage::English));
    let st = c.toggle_language().unwrap();
    assert_eq!(st.language, Some(TokenLanguage::Japanese));
}

#[test]
fn backspace_keeps_opening_marks_when_deleting_a_romaji_unit() {
    for (raw, expected) in [("(kisha", "(ki"), ("「kisha", "「ki"), ("(3ji", "(3")] {
        let (mut c, _) = composer();
        let (_, st) = type_keys(&mut c, raw);
        assert_eq!(st.language, Some(TokenLanguage::Japanese), "{raw}");
        assert_eq!(
            press(&mut c, Key::Backspace).preedit.text(),
            type_keys(&mut composer().0, expected).1.preedit.text(),
            "{raw}"
        );
    }
}

#[test]
fn backspace_removes_a_romaji_unit_after_a_number() {
    for (raw, number) in [
        ("3ji", "3"),
        ("1,000ko", "1,000"),
        ("1.5ji", "1.5"),
        ("ashita9ji", "ashita9"),
    ] {
        let (mut c, _) = composer();
        let (_, st) = type_keys(&mut c, raw);
        assert_eq!(st.language, Some(TokenLanguage::Japanese), "{raw}");
        let st = press(&mut c, Key::Backspace);
        assert_eq!(st.preedit.text(), number, "{raw}");
        assert_eq!(st.language, Some(TokenLanguage::English), "{raw}");
    }

    let (mut c, _) = composer();
    type_keys(&mut c, "3jika");
    let st = press(&mut c, Key::Backspace);
    assert!(
        st.candidates
            .iter()
            .any(|candidate| candidate.text == "3ji")
    );
    assert_eq!(press(&mut c, Key::Backspace).preedit.text(), "3");
}

#[test]
fn a_number_after_punctuation_is_edited_and_converted_like_other_parts() {
    let (mut c, engine) = composer();
    let (_, st) = type_keys(&mut c, "ok,3ji");
    assert_eq!(st.language, Some(TokenLanguage::Mixed));
    assert_eq!(st.preedit.text(), "ok,3じ");
    let st = press(&mut c, Key::Space);
    assert_eq!(st.committed, None);
    assert_eq!(st.preedit.segments[0].text, "ok,");
    assert_eq!(
        engine.log.lock().unwrap().actions.last(),
        Some(&trimasel_conversion::EngineAction::Convert)
    );

    // Like other English before Japanese, `ok,` is split off while typing.
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "ok,3jini");
    assert_eq!(st.language, Some(TokenLanguage::Japanese));
    assert_eq!(st.preedit.segments[0].text, "ok,");
    let st = type_keys(&mut c, "\n").1;
    assert!(st.committed.is_some_and(|text| text.starts_with("ok,3")));
    for raw in ["ok,10:30kara", "ok,50%kurai"] {
        let (mut c, _) = composer();
        let (_, st) = type_keys(&mut c, raw);
        assert_eq!(st.language, Some(TokenLanguage::Japanese), "{raw}");
        assert_eq!(st.preedit.segments[0].text, "ok,", "{raw}");
    }

    for (raw, expected) in [
        ("3ji,iko", "3ji,i"),
        ("3ji,", "3ji"),
        ("hai,3ji", "hai,3"),
        ("10ji,2", "10ji,"),
        ("10:30kara", "10:30ka"),
        ("10:30ka", "10:30"),
        ("10:30", "10:3"),
        ("50%kisha", "50%ki"),
        ("50%ki", "50%"),
        ("50%", "50"),
    ] {
        let (mut c, _) = composer();
        type_keys(&mut c, raw);
        let st = press(&mut c, Key::Backspace);
        let typed = type_keys(&mut composer().0, expected).1;
        assert_eq!(st.preedit.text(), typed.preedit.text(), "{raw}");
        assert_eq!(st.language, typed.language, "{raw}");
    }
}

#[test]
fn backspace_edits_romaji_units_and_reopens_split_words() {
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "kisha");
    assert_eq!(st.preedit.text(), "きしゃ");
    let st = press(&mut c, Key::Backspace);
    assert_eq!(st.preedit.text(), "き");

    let last = press(&mut c, Key::Backspace);
    assert!(last.consumed);
    assert!(last.is_idle());
    assert_eq!(last.committed, None);

    let idle = press(&mut c, Key::Backspace);
    assert!(!idle.consumed);
    assert_eq!(idle.committed, None);

    let (mut c, _) = composer();
    type_keys(&mut c, "githubno");
    press(&mut c, Key::Backspace);
    let st = press(&mut c, Key::Backspace);
    assert_eq!(st.preedit.text(), "github");
    assert_eq!(st.language, Some(TokenLanguage::English));

    // `ok` was split off while typing; Backspace walks back into it.
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "okwaka");
    assert_eq!(st.preedit.segments[0].text, "ok");
    assert_eq!(st.preedit.text(), "okわか");
    assert_eq!(press(&mut c, Key::Backspace).preedit.text(), "okわ");
    assert_eq!(press(&mut c, Key::Backspace).preedit.text(), "ok");
    let st = press(&mut c, Key::Backspace);
    assert_eq!(st.preedit.text(), "お");
}

#[test]
fn backspace_edits_the_last_romaji_unit_after_punctuation() {
    for (raw, expected) in [("sou,kisha", "そう、き"), ("sou!kisha", "そう！き")] {
        let (mut c, _) = composer();
        let (_, st) = type_keys(&mut c, raw);
        assert_eq!(st.language, Some(TokenLanguage::Japanese), "{raw}");
        let st = press(&mut c, Key::Backspace);
        assert_eq!(st.preedit.text(), expected, "{raw}");
        press(&mut c, Key::Backspace);
        assert_eq!(press(&mut c, Key::Backspace).preedit.text(), "そう");
    }
}

#[test]
fn punctuation_follows_the_previous_language() {
    let (mut c, _) = composer();
    type_keys(&mut c, "wakatta \n");
    let (_, st) = type_keys(&mut c, ".");
    assert_eq!(st.language, Some(TokenLanguage::Japanese));
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "ok!");
    assert_eq!(st.language, Some(TokenLanguage::English));
}

#[test]
fn committed_text_becomes_context_for_the_engine() {
    let (mut c, engine) = composer();
    c.set_context("前の文。", "");
    type_keys(&mut c, "hello ");
    type_keys(&mut c, "kyouha");
    let log = engine.log.lock().unwrap();
    assert_eq!(
        log.contexts.last().map(|(p, _)| p.as_str()),
        Some("前の文。hello ")
    );
}

/// The text around the cursor the engine works with for the next token, and
/// the language `no` gets there. Nothing is committed.
fn context_and_language(
    c: &mut Composer,
    engine: &FakeEngine,
) -> ((String, String), Option<TokenLanguage>) {
    let language = type_keys(c, "no").1.language;
    c.revert().unwrap();
    let context = engine.log.lock().unwrap().contexts.last().cloned();
    (context.unwrap_or_default(), language)
}

fn around(preceding: &str, following: &str) -> (String, String) {
    (preceding.to_owned(), following.to_owned())
}

#[test]
fn a_delivered_backspace_takes_the_last_character_out_of_the_context() {
    let (mut c, engine) = composer();
    c.set_context("今日は", "続き");
    type_keys(&mut c, "ok ");
    let english = Some(TokenLanguage::English);
    let japanese = Some(TokenLanguage::Japanese);
    for (preceding, language) in [
        ("今日はok ", english),
        ("今日はok", english),
        ("今日はo", english),
        ("今日は", japanese),
        ("今日", japanese),
        ("今", japanese),
        ("", japanese),
        // The field may hold text from before this session.
        ("", japanese),
    ] {
        assert_eq!(
            context_and_language(&mut c, &engine),
            (around(preceding, "続き"), language)
        );
        c.key_delivered(Key::Backspace);
    }
}

#[test]
fn delivered_line_breaks_count_toward_the_context_limit() {
    let engine = FakeEngine::default();
    let mut c = ModelessComposer::with_config(
        engine.clone(),
        OverrideStore::in_memory(),
        ComposerConfig {
            context_limit: 3,
            ..Default::default()
        },
    );
    c.set_context("前🦀I", "後");
    for (text, language) in [
        ("🦀I", TokenLanguage::English),
        ("I", TokenLanguage::English),
        ("", TokenLanguage::Japanese),
    ] {
        c.key_delivered(Key::Enter);
        assert_eq!(
            context_and_language(&mut c, &engine),
            (around(text, "後"), Some(language))
        );
    }
    c.key_delivered(Key::Backspace);
    assert_eq!(context_and_language(&mut c, &engine).0, around("", "後"));
}

#[test]
fn a_delivered_enter_keeps_the_context_and_backspace_takes_it_back_first() {
    let (mut c, engine) = composer();
    let hello = (around("hello ", ""), Some(TokenLanguage::English));
    type_keys(&mut c, "hello ");
    // The engine never sees the line breaks.
    for _ in 0..2 {
        c.key_delivered(Key::Enter);
        assert_eq!(context_and_language(&mut c, &engine), hello);
    }
    type_keys(&mut c, "a");
    press(&mut c, Key::Enter);
    assert_eq!(context_and_language(&mut c, &engine).0.0, "hello a");
    // The new line's text, then the two line breaks, then the older text.
    for _ in 0..3 {
        c.key_delivered(Key::Backspace);
        assert_eq!(context_and_language(&mut c, &engine), hello);
    }
    c.key_delivered(Key::Backspace);
    assert_eq!(context_and_language(&mut c, &engine).0.0, "hello");
}

#[test]
fn a_delivered_key_that_moves_the_cursor_forgets_the_context() {
    for key in [
        Key::Tab,
        Key::Left,
        Key::Right,
        Key::Up,
        Key::Down,
        Key::Home,
        Key::End,
    ] {
        let (mut c, engine) = composer();
        c.set_context("前の文。", "続き");
        type_keys(&mut c, "hello ");
        // Not delivered yet: the text still stands before the cursor.
        press(&mut c, key);
        assert_eq!(
            context_and_language(&mut c, &engine),
            (
                around("前の文。hello ", "続き"),
                Some(TokenLanguage::English)
            ),
            "{key:?}"
        );
        c.key_delivered(key);
        assert_eq!(
            context_and_language(&mut c, &engine),
            (around("", ""), Some(TokenLanguage::Japanese)),
            "{key:?}"
        );
    }
}

#[test]
fn an_emptied_context_also_ends_what_the_engine_remembers() {
    // The engine converts after the words it committed itself while it is
    // told nothing about the field, so a new session has to take over.
    for (keys, delivered) in [
        ("kyouha \n", vec![Key::Backspace; 3]),
        ("kyouha \n", vec![Key::Left]),
        // The line break in the field is no text to tell the engine about.
        ("\nkyouha \n", vec![Key::Backspace; 3]),
    ] {
        let (mut c, engine) = composer();
        for part in keys.split_inclusive('\n') {
            if !type_keys(&mut c, part).1.consumed {
                c.key_delivered(Key::Enter);
            }
        }
        let (last, before) = delivered.split_last().unwrap();
        for &key in before {
            c.key_delivered(key);
            context_and_language(&mut c, &engine);
        }
        assert_eq!(engine.log.lock().unwrap().sessions_created, 1, "{keys:?}");
        c.key_delivered(*last);
        context_and_language(&mut c, &engine);
        assert_eq!(engine.log.lock().unwrap().sessions_created, 2, "{keys:?}");
    }
}

#[test]
fn discarded_text_leaves_the_end_of_the_context() {
    let japanese = Some(TokenLanguage::Japanese);
    let english = Some(TokenLanguage::English);
    for (discarded, preceding, language) in [
        ("hello ", "今日は", japanese),
        ("llo ", "今日はhe", english),
        // Not at the end of the record: nothing to take out.
        ("今日は", "今日はhello ", english),
        ("", "今日はhello ", english),
    ] {
        let (mut c, engine) = composer();
        c.set_context("今日は", "続き");
        type_keys(&mut c, "hello ");
        c.text_discarded(discarded);
        assert_eq!(
            context_and_language(&mut c, &engine),
            (around(preceding, "続き"), language),
            "{discarded:?}"
        );
    }
}

#[test]
fn discarding_more_text_than_the_context_holds_empties_it() {
    let limit = ComposerConfig::default().context_limit;
    let (mut c, engine) = composer();
    let text = format!("今日は{} ", "a".repeat(limit));
    c.set_context(&text, "");
    c.text_discarded(&text);
    assert_eq!(
        context_and_language(&mut c, &engine),
        (around("", ""), Some(TokenLanguage::Japanese))
    );
}

#[test]
fn a_word_typed_after_discarded_text_stays_and_the_next_gets_a_new_session() {
    // While converting, or after the cursor moved inside the word, the keys
    // alone no longer describe the word.
    for keys in [&[][..], &[Key::Space], &[Key::Left]] {
        let (mut c, engine) = composer();
        // `n` commits the converted word and starts the next one.
        let (committed, _) = type_keys(&mut c, "kyouha n");
        assert_eq!(committed, "今日は");
        type_keys(&mut c, "o");
        for &key in keys {
            press(&mut c, key);
        }
        let shown = c.state().preedit;
        c.text_discarded(&committed);
        assert_eq!(c.state().preedit, shown, "{keys:?}");
        let committed = press(&mut c, Key::Enter).committed;
        assert_eq!(committed.as_deref(), Some("の"), "{keys:?}");
        assert_eq!(engine.log.lock().unwrap().sessions_created, 1, "{keys:?}");
        assert_eq!(context_and_language(&mut c, &engine).0, around("の", ""));
        assert_eq!(engine.log.lock().unwrap().sessions_created, 2, "{keys:?}");
        assert_eq!(engine.open_sessions(), 1, "{keys:?}");
    }
}

#[test]
fn an_engine_session_that_cannot_be_closed_costs_no_key() {
    let (mut c, engine) = composer();
    type_keys(&mut c, "hello ");
    c.text_discarded("hello ");
    engine
        .refuse_delete
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let (_, state) = type_keys(&mut c, "no");
    assert_eq!(state.preedit.text(), "の");
    assert_eq!(engine.log.lock().unwrap().sessions_created, 2);
}

#[test]
fn a_private_key_does_not_touch_the_engine_session() {
    let (mut c, engine) = composer();
    type_keys(&mut c, "kyouha \n");
    c.set_private(true).unwrap();
    c.key_delivered(Key::Backspace);
    c.text_discarded("今日は");
    c.set_private(false).unwrap();
    type_keys(&mut c, "no");
    assert_eq!(engine.log.lock().unwrap().sessions_created, 1);
}

#[test]
fn every_character_of_the_field_text_reaches_the_engine() {
    let (mut c, engine) = composer();
    let text = "一行目\n二行目\u{2028}三行目";
    c.set_context(text, "");
    assert_eq!(context_and_language(&mut c, &engine).0, around(text, ""));
}

#[test]
fn other_delivered_keys_leave_the_context_alone() {
    let (mut c, engine) = composer();
    type_keys(&mut c, "hello ");
    for key in [Key::Char('x'), Key::Space, Key::Delete, Key::Escape] {
        c.key_delivered(key);
        assert_eq!(
            context_and_language(&mut c, &engine),
            (around("hello ", ""), Some(TokenLanguage::English)),
            "{key:?}"
        );
    }
}

#[test]
fn delivered_keys_do_not_change_a_context_the_caller_keeps() {
    let engine = FakeEngine::default();
    let mut c = ModelessComposer::with_config(
        engine.clone(),
        OverrideStore::in_memory(),
        ComposerConfig {
            track_context: false,
            ..ComposerConfig::default()
        },
    );
    c.set_context("hello ", "続き");
    for key in [Key::Backspace, Key::Left] {
        c.key_delivered(key);
        c.text_discarded("hello ");
        assert_eq!(
            context_and_language(&mut c, &engine),
            (around("hello ", "続き"), Some(TokenLanguage::English)),
            "{key:?}"
        );
    }
}

#[test]
fn first_key_after_recovery_uses_the_latest_field_context() {
    let primary = FakeEngine::default();
    let resilient = ResilientEngine::new(
        Box::new(primary.clone()),
        RestartPolicy {
            backoff: vec![Duration::ZERO],
        },
    );
    let mut c = ModelessComposer::new(resilient, OverrideStore::in_memory());
    c.engine_mut().start().unwrap();
    c.set_context("旧", "文");
    type_keys(&mut c, "k");
    primary.up.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(type_keys(&mut c, "a").0, "ka");

    c.set_context("新", "続き");
    let (_, state) = type_keys(&mut c, "k");
    assert!(!state.is_idle());
    assert_eq!(
        primary.log.lock().unwrap().contexts,
        [("旧".into(), "文".into()), ("新".into(), "続き".into())]
    );
}

#[test]
fn degraded_engine_never_drops_keys() {
    let primary = FakeEngine::default();
    let resilient = ResilientEngine::new(
        Box::new(primary.clone()),
        RestartPolicy {
            backoff: vec![Duration::from_secs(3600)],
        },
    );
    let mut c = ModelessComposer::new(resilient, OverrideStore::in_memory());
    c.engine_mut().start().unwrap();
    let (_, st) = type_keys(&mut c, "kyou");
    assert_eq!(st.preedit.text(), "きょう");
    // The conversion server crashes and cannot restart.
    primary
        .allow_start
        .store(false, std::sync::atomic::Ordering::SeqCst);
    primary.up.store(false, std::sync::atomic::Ordering::SeqCst);
    let (committed, st) = type_keys(&mut c, "ha");
    assert_eq!(committed, "kyouha", "every key arrives as typed");
    assert!(st.is_idle());
    let (committed, _) = type_keys(&mut c, "ok ");
    assert_eq!(committed, "ok ");
}

#[test]
fn crash_during_async_poll_commits_the_pending_keys_once() {
    let mut primary = FakeEngine::default();
    primary.async_delay = Some(Duration::ZERO);
    let resilient =
        ResilientEngine::new(Box::new(primary.clone()), RestartPolicy { backoff: vec![] });
    let mut c = ModelessComposer::new(resilient, OverrideStore::in_memory());
    c.engine_mut().start().unwrap();
    type_keys(&mut c, "kyou");
    assert!(c.poll_async().unwrap().is_none());
    assert_eq!(c.state().preedit.text(), "きょう");

    primary.up.store(false, std::sync::atomic::Ordering::SeqCst);
    let state = c
        .poll_async()
        .unwrap()
        .expect("fallback must update the view");
    assert_eq!(state.committed.as_deref(), Some("kyou"));
    assert!(state.is_idle());
    assert!(c.poll_async().unwrap().is_none());
    assert_eq!(type_keys(&mut c, "a").0, "a");
}

#[test]
fn degraded_engine_during_a_mixed_token_commits_keys_once() {
    let primary = FakeEngine::default();
    let resilient = ResilientEngine::new(
        Box::new(primary.clone()),
        RestartPolicy {
            backoff: vec![Duration::from_secs(3600)],
        },
    );
    let mut c = ModelessComposer::new(resilient, OverrideStore::in_memory());
    c.engine_mut().start().unwrap();
    let (_, st) = type_keys(&mut c, "deworldnihairu");
    assert_eq!(st.language, Some(TokenLanguage::Mixed));
    primary
        .allow_start
        .store(false, std::sync::atomic::Ordering::SeqCst);
    primary.up.store(false, std::sync::atomic::Ordering::SeqCst);
    let st = press(&mut c, Key::Space);
    assert_eq!(st.committed.as_deref(), Some("deworldnihairu"));
    assert!(st.is_idle());
}

#[test]
fn a_mixed_reading_picked_after_a_crash_is_committed_once() {
    let primary = FakeEngine::default();
    let resilient =
        ResilientEngine::new(Box::new(primary.clone()), RestartPolicy { backoff: vec![] });
    let mut c = ModelessComposer::new(resilient, OverrideStore::in_memory());
    c.engine_mut().start().unwrap();
    type_keys(&mut c, "kyouhagithub");
    primary.up.store(false, std::sync::atomic::Ordering::SeqCst);
    let st = c.select(ViewCandidateId::Mixed).unwrap();
    assert_eq!(st.committed.as_deref(), Some("きょうはgithub"));
    assert!(st.is_idle());
    assert_eq!(type_keys(&mut c, "ok ").0, "ok ");
}

#[test]
fn debug_output_leaves_typed_text_out() {
    let (mut c, _) = composer();
    type_keys(&mut c, "himitsu");
    let mut store = OverrideStore::in_memory();
    store.record("himitsu", Language::English).unwrap();
    for text in [format!("{c:?}"), format!("{store:?}")] {
        assert!(!text.contains("himitsu"), "{text}");
    }
}

#[test]
fn escape_returns_to_the_reading_then_discards_then_passes_through() {
    let (mut c, _) = composer();
    type_keys(&mut c, "kyouha");
    assert_eq!(press(&mut c, Key::Space).preedit.text(), "今日は");
    let reading = press(&mut c, Key::Escape);
    assert_eq!(reading.preedit.text(), "きょうは");
    assert!(reading.consumed && reading.committed.is_none());
    let cancelled = press(&mut c, Key::Escape);
    assert!(cancelled.consumed && cancelled.is_idle());
    assert!(cancelled.committed.is_none());
    assert!(!press(&mut c, Key::Escape).consumed);
}

#[test]
fn tab_commits_the_highlighted_candidate_and_still_moves_focus() {
    let (mut c, _) = composer();
    type_keys(&mut c, "kyouha");
    let second = trimasel_conversion::CandidateId(1);
    assert!(!c.highlight(second).unwrap().consumed);
    press(&mut c, Key::Space);
    let selected = c.highlight(second).unwrap();
    assert_eq!(selected.preedit.text(), "京は");
    assert!(selected.committed.is_none());
    let tab = press(&mut c, Key::Tab);
    assert_eq!(tab.committed.as_deref(), Some("京は"));
    assert!(!tab.consumed);
    assert!(tab.is_idle());
    assert!(press(&mut c, Key::Tab).committed.is_none());
}

#[test]
fn manual_privacy_and_password_fields_are_independent() {
    let (mut c, engine) = composer();
    c.set_context("before", "after");
    type_keys(&mut c, "kyouha");
    let private = c.set_private(true).unwrap();
    assert!(private.is_idle() && private.committed.is_none());
    let calls = engine.log.lock().unwrap().text_calls();
    c.set_field_hint(FieldHint::Password).unwrap();
    c.set_private(false).unwrap();
    assert!(c.is_private());
    c.set_context("secret", "hidden");
    assert_eq!(type_keys(&mut c, "a b").0, "a b");
    assert_eq!(engine.log.lock().unwrap().text_calls(), calls);
    c.set_field_hint(FieldHint::Chat).unwrap();
    assert!(!c.is_direct());
    type_keys(&mut c, "a");
    let log = engine.log.lock().unwrap();
    assert_eq!(log.contexts.last(), Some(&(String::new(), String::new())));
}

#[test]
fn ambiguous_words_use_only_retained_field_context() {
    for (limit, expected) in [
        (0, TokenLanguage::Japanese),
        (2, TokenLanguage::Japanese),
        (3, TokenLanguage::English),
    ] {
        let config = trimasel_modeless::ComposerConfig {
            context_limit: limit,
            ..Default::default()
        };
        let mut c = ModelessComposer::with_config(
            FakeEngine::default(),
            OverrideStore::in_memory(),
            config,
        );
        c.set_context("I, ", "");
        let (_, state) = type_keys(&mut c, "no");
        assert_eq!(state.language, Some(expected), "limit {limit}");
    }
}

#[test]
fn context_limit_keeps_whole_scalars_and_sends_only_changed_context() {
    for (limit, expected) in [(0, ""), (2, "🦀文"), (3, "前🦀文")] {
        let engine = FakeEngine::default();
        let config = trimasel_modeless::ComposerConfig {
            context_limit: limit,
            ..Default::default()
        };
        let mut c =
            ModelessComposer::with_config(engine.clone(), OverrideStore::in_memory(), config);
        c.set_context("前🦀文", "後");
        type_keys(&mut c, "kyouha");
        assert_eq!(
            engine.log.lock().unwrap().contexts,
            [(expected.into(), "後".into())]
        );
    }
}

#[test]
fn navigation_hands_english_text_to_the_engine_once() {
    let (mut c, engine) = composer();
    type_keys(&mut c, "hello");
    for key in [Key::Left, Key::Home, Key::Right] {
        let state = press(&mut c, key);
        assert!(state.consumed);
        assert_eq!(state.preedit.text(), "hello");
    }
    assert_eq!(
        engine.log.lock().unwrap().actions,
        [trimasel_conversion::EngineAction::TransliterateHalfAscii]
    );
    assert!(press(&mut c, Key::Escape).is_idle());
}

#[test]
fn fallback_keeps_the_key_typed_during_conversion_or_cursor_editing() {
    for key in [Key::End, Key::Space] {
        let primary = FakeEngine::default();
        let resilient =
            ResilientEngine::new(Box::new(primary.clone()), RestartPolicy { backoff: vec![] });
        let mut c = ModelessComposer::new(resilient, OverrideStore::in_memory());
        c.engine_mut().start().unwrap();
        type_keys(&mut c, "kyouha");
        press(&mut c, key);
        primary.up.store(false, std::sync::atomic::Ordering::SeqCst);

        let (committed, state) = type_keys(&mut c, "X");
        assert_eq!(committed, "kyouhaX", "{key:?}");
        assert!(state.is_idle());
        assert_eq!(type_keys(&mut c, "a").0, "a");
    }
}

#[test]
fn typing_english_word_before_suru_keeps_singular_and_japanese_s() {
    for (raw, expected) in [
        ("friendsuru", "friendする"),
        ("friendshita", "friendした"),
        ("friendshimasu", "friendします"),
        ("settingshita", "settingした"),
        ("filesakusei", "fileさくせい"),
        ("modshokai", "modしょかい"),
        ("avatarshita", "avatarした"),
        ("settingsha", "settingsは"),
        ("settingshenkou", "settingsへんこう"),
        ("friendsga", "friendsが"),
        ("friendssuru", "friendsする"),
        ("friends", "friends"),
        ("friends-only", "friends-only"),
        ("friendsuse", "friendsuse"),
        ("friendsonly", "friendsonly"),
        ("friendsok", "friendsok"),
    ] {
        let (mut c, _) = composer();
        let (early, _) = type_keys(&mut c, raw);
        let commit = press(&mut c, Key::Enter).committed.unwrap_or_default();
        assert_eq!(format!("{early}{commit}"), expected, "{raw}");
    }

    // While typing `settingshita`, `settingsh` waits for the next vowel before
    // deciding between `settingsは` and `settingした`.
    let (mut c, _) = composer();
    assert_eq!(type_keys(&mut c, "settings").1.preedit.text(), "settings");
    assert_eq!(type_keys(&mut c, "h").1.preedit.text(), "settingsh");
    assert_eq!(type_keys(&mut c, "i").1.preedit.text(), "settingし");
    assert_eq!(type_keys(&mut c, "ta").1.preedit.text(), "settingした");
}

#[test]
fn unknown_english_prefixes_are_not_split_off_while_typing() {
    for (typed, expected) in [
        ("anocondition", "あのcondition"),
        ("anoconditionga", "あのconditionが"),
        ("anoenvironment", "あのenvironment"),
        ("anosubscription", "あのsubscription"),
        ("anorelationship", "あのrelationship"),
        ("anotemperature", "あのtemperature"),
        ("konoframework", "このframework"),
        ("oreversion", "おれversion"),
        ("international", "international"),
        ("International", "International"),
        ("accommodations", "accommodations"),
        ("Accommodations", "Accommodations"),
        ("accountability", "accountability"),
        ("Initiations", "Initiations"),
        ("VRChat-Animations", "VRChat-Animations"),
        ("Friend-Initiations", "Friend-Initiations"),
        ("No-Initiations", "No-Initiations"),
        ("friend-international", "friend-international"),
    ] {
        assert_eq!(typed_and_entered(typed), expected, "{typed}");
    }

    // Even after an English word, an ambiguous single letter (`I`) must not
    // pin early while a longer English word is still being typed.
    let (mut c, _) = composer();
    let (mut out, _) = type_keys(&mut c, "hello Initiations");
    out.push_str(&press(&mut c, Key::Enter).committed.unwrap_or_default());
    assert_eq!(out, "hello Initiations");

    // Teaching an ambiguous lexicon word (`I`, `a`) for standalone use does
    // not make it pin early in the middle of a longer capitalized word.
    let mut store = OverrideStore::in_memory();
    store.record("I", Language::English).unwrap();
    store.record("a", Language::English).unwrap();
    for word in ["Initiations", "Animations"] {
        let mut c = ModelessComposer::new(FakeEngine::default(), store.clone());
        let (mut out, _) = type_keys(&mut c, word);
        out.push_str(&press(&mut c, Key::Enter).committed.unwrap_or_default());
        assert_eq!(out, word, "{word}");
    }

    // Known English words (lexicon, uppercase, punctuation-edged, hyphenated)
    // still split off while typing so Backspace removes one Japanese syllable.
    for (typed, after_bs) in [
        ("githubnowo", "githubの"),
        ("Githubnowo", "Githubの"),
        ("VRChatnowo", "VRChatの"),
        ("ok,wakatta", "ok,わかt"),
        ("(githubnowo", "(githubの"),
        ("friend-onlyge-mu", "friend-onlyげー"),
    ] {
        let (mut c, _) = composer();
        type_keys(&mut c, typed);
        assert_eq!(
            press(&mut c, Key::Backspace).preedit.text(),
            after_bs,
            "{typed}"
        );
    }

    // Learned English words (alone, capitalized, or hyphenated) also split off
    // while typing.
    let mut store = OverrideStore::in_memory();
    store.record("trimasel", Language::English).unwrap();
    let mut c = ModelessComposer::new(FakeEngine::default(), store);
    for (typed, after_bs) in [
        ("trimaselnowo", "trimaselの"),
        ("Trimaselnowo", "Trimaselの"),
        ("trimasel-onlydesu", "trimasel-onlyで"),
    ] {
        type_keys(&mut c, typed);
        assert_eq!(
            press(&mut c, Key::Backspace).preedit.text(),
            after_bs,
            "{typed}"
        );
        c.revert().unwrap();
    }
}

#[test]
fn parenthesized_percentages_and_times_keep_preceding_japanese() {
    for (typed, expected_preedit, expected_committed) in [
        ("wakatta(50%)", "わかった(50%)", "分かった(50%)"),
        ("wakatta(10:30)", "わかった(10:30)", "分かった(10:30)"),
        ("wakatta(50%-60%)", "わかった(50%-60%)", "分かった(50%-60%)"),
        (
            "wakatta(10:30-11:30)",
            "わかった(10:30-11:30)",
            "分かった(10:30-11:30)",
        ),
        ("wakatta(16:9)", "わかった(16:9)", "分かった(16:9)"),
        ("wakatta（50%）", "わかった（50%）", "分かった（50%）"),
        ("wakatta「10:30」", "わかった「10:30」", "分かった「10:30」"),
        ("wakatta『10:30』", "わかった『10:30』", "分かった『10:30』"),
        ("wakatta【50%】", "わかった【50%】", "分かった【50%】"),
        (
            "wakatta(50%),sorede",
            "わかった(50%),それで",
            "分かった(50%),それで",
        ),
    ] {
        let (mut c, _) = composer();
        let (_, st) = type_keys(&mut c, typed);
        assert_eq!(st.preedit.text(), expected_preedit, "typing {typed}");
        let committed = press(&mut c, Key::Enter).committed.unwrap_or_default();
        assert_eq!(committed, expected_committed, "commit {typed}");
    }

    // English words, function calls, ports, code brackets, and malformed
    // percentages stay as typed.
    for typed in [
        "foo(50%)",
        "foo(10:30)",
        "print(50%)",
        "foo(sakura-1:8080)",
        "wakatta(50%%)",
        "wakatta(a:10)",
        "wakatta[50%]",
        "wakatta(50)50%",
    ] {
        let (mut c, _) = composer();
        let (_, st) = type_keys(&mut c, typed);
        assert_eq!(st.preedit.text(), typed, "typing {typed}");
        let committed = press(&mut c, Key::Enter).committed.unwrap_or_default();
        assert_eq!(committed, typed, "commit {typed}");
    }
}

#[test]
fn mixed_preview_keeps_kana_when_punctuation_follows_a_pending_letter() {
    for (typed, expected_preedit, expected_mixed) in [
        (
            "kyouhagithubsorekak!",
            "きょうはgithubそれかk！",
            "きょうはgithubそれかk！",
        ),
        (
            "kyouhagithubsorekak)",
            "きょうはgithubそれかk)",
            "きょうはgithubそれかk)",
        ),
        (
            "kyouhagithubsorekak」",
            "きょうはgithubそれかk」",
            "きょうはgithubそれかk」",
        ),
        (
            "kyouhagithubsorekak~",
            "きょうはgithubそれかk～",
            "きょうはgithubそれかk～",
        ),
        (
            "kyouhagithubsoren!",
            "きょうはgithubそれん！",
            "きょうはgithubそれん！",
        ),
        (
            "kyouhagithubsoren",
            "きょうはgithubそれn",
            "きょうはgithubそれん",
        ),
    ] {
        let (mut c, _) = composer();
        let (_, st) = type_keys(&mut c, typed);
        assert_eq!(st.language, Some(TokenLanguage::Mixed), "{typed}");
        assert_eq!(st.preedit.text(), expected_preedit, "preedit {typed}");
        assert_eq!(st.candidates[0].id, ViewCandidateId::Mixed, "{typed}");
        assert_eq!(
            st.candidates[0].text, expected_mixed,
            "mixed candidate {typed}"
        );
        let committed = c
            .select(ViewCandidateId::Mixed)
            .unwrap()
            .committed
            .unwrap_or_default();
        assert_eq!(committed, expected_mixed, "select mixed {typed}");
    }

    // Backspace steps back cleanly through the punctuation and pending letter.
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "kyouhagithubsorekak!");
    assert_eq!(st.preedit.text(), "きょうはgithubそれかk！");
    assert_eq!(
        press(&mut c, Key::Backspace).preedit.text(),
        "きょうはgithubそれかk"
    );
    assert_eq!(
        press(&mut c, Key::Backspace).preedit.text(),
        "きょうはgithubそれか"
    );
}

#[test]
fn numbered_english_word_splits_live_while_typing_and_keeps_single_letter_variants() {
    // Live split while typing `quest3deasobu` pins `quest3` once two kana are
    // present, switching the active token to Japanese so Backspace removes a
    // romaji unit and Space converts.
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "quest3d");
    assert_eq!(st.preedit.text(), "quest3d");
    assert_eq!(st.language, Some(TokenLanguage::English));
    let (_, st) = type_keys(&mut c, "e");
    assert_eq!(st.preedit.text(), "quest3で");
    assert_eq!(st.language, Some(TokenLanguage::Mixed));
    let (_, st) = type_keys(&mut c, "asobu");
    assert_eq!(st.preedit.segments[0].text, "quest3");
    assert_eq!(st.preedit.text(), "quest3であそぶ");
    assert_eq!(st.language, Some(TokenLanguage::Japanese));
    assert_eq!(press(&mut c, Key::Backspace).preedit.text(), "quest3であそ");
    type_keys(&mut c, "bu");
    assert_eq!(press(&mut c, Key::Space).preedit.text(), "quest3であそぶ");
    let committed = press(&mut c, Key::Enter).committed.unwrap_or_default();
    assert_eq!(committed, "quest3であそぶ");

    // Pressing Enter on `quest3de` commits mixed without needing Space.
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "quest3de");
    assert_eq!(st.preedit.text(), "quest3で");
    let committed = press(&mut c, Key::Enter).committed.unwrap_or_default();
    assert_eq!(committed, "quest3で");

    // Single-letter model variants stay English.
    for typed in ["iphone16e", "test1a", "unity3d"] {
        let (mut c, _) = composer();
        let (_, st) = type_keys(&mut c, typed);
        assert_eq!(st.preedit.text(), typed, "typing {typed}");
        assert_eq!(st.language, Some(TokenLanguage::English), "{typed}");
        let committed = press(&mut c, Key::Enter).committed.unwrap_or_default();
        assert_eq!(committed, typed, "commit {typed}");
    }
}

#[test]
fn everyday_romaji_english_words_and_pro_commit_as_typed() {
    for typed in ["message", "log-in-button", "one-minute", "quest2pro"] {
        let (mut c, _) = composer();
        let (_, st) = type_keys(&mut c, typed);
        assert_eq!(st.preedit.text(), typed, "typing {typed}");
        assert_eq!(st.language, Some(TokenLanguage::English), "{typed}");
        let committed = press(&mut c, Key::Enter).committed.unwrap_or_default();
        assert_eq!(committed, typed, "commit {typed}");
    }

    // `quest2prode` splits cleanly into `quest2pro` + `で`.
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "quest2prode");
    assert_eq!(st.preedit.text(), "quest2proで");
    let committed = press(&mut c, Key::Enter).committed.unwrap_or_default();
    assert_eq!(committed, "quest2proで");

    // Ambiguous `date` stays Japanese alone (`だて`) and becomes English after
    // an English word (`release date`).
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "date");
    assert_eq!(st.preedit.text(), "だて");
    assert_eq!(st.language, Some(TokenLanguage::Japanese));

    let (mut c, _) = composer();
    type_keys(&mut c, "release");
    assert_eq!(
        press(&mut c, Key::Space).committed.as_deref(),
        Some("release ")
    );
    let (_, st) = type_keys(&mut c, "date");
    assert_eq!(st.preedit.text(), "date");
    assert_eq!(st.language, Some(TokenLanguage::English));
    assert_eq!(press(&mut c, Key::Enter).committed.as_deref(), Some("date"));
}

#[derive(Clone, Default)]
struct EngineFaults {
    on_context: std::sync::Arc<std::sync::atomic::AtomicBool>,
    on_revert: std::sync::Arc<std::sync::atomic::AtomicBool>,
    on_convert: std::sync::Arc<std::sync::atomic::AtomicBool>,
    on_submit: std::sync::Arc<std::sync::atomic::AtomicBool>,
    on_select_candidate: std::sync::Arc<std::sync::atomic::AtomicBool>,
    on_half_ascii: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Crash right before the Nth `send_key` call (1-based; 0 = disabled).
    on_key: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

struct FaultyEngine {
    inner: FakeEngine,
    faults: EngineFaults,
}

impl FaultyEngine {
    fn new(inner: FakeEngine) -> (Self, EngineFaults) {
        let faults = EngineFaults::default();
        (
            Self {
                inner,
                faults: faults.clone(),
            },
            faults,
        )
    }
}

impl trimasel_conversion::ConversionEngine for FaultyEngine {
    fn flavor(&self) -> trimasel_conversion::EngineFlavor {
        self.inner.flavor()
    }
    fn start(&mut self) -> trimasel_conversion::EngineResult<()> {
        self.inner.start()
    }
    fn stop(&mut self) {
        self.inner.stop();
    }
    fn health(&self) -> trimasel_conversion::EngineHealth {
        self.inner.health()
    }
    fn capabilities(&self) -> trimasel_conversion::EngineCapabilities {
        self.inner.capabilities()
    }
    fn create_session(
        &mut self,
    ) -> trimasel_conversion::EngineResult<trimasel_conversion::SessionHandle> {
        self.inner.create_session()
    }
    fn delete_session(
        &mut self,
        h: trimasel_conversion::SessionHandle,
    ) -> trimasel_conversion::EngineResult<()> {
        self.inner.delete_session(h)
    }
    fn set_context(
        &mut self,
        h: trimasel_conversion::SessionHandle,
        p: &str,
        f: &str,
    ) -> trimasel_conversion::EngineResult<()> {
        use std::sync::atomic::Ordering;
        if self.faults.on_context.swap(false, Ordering::SeqCst) {
            self.inner.up.store(false, Ordering::SeqCst);
        }
        self.inner.set_context(h, p, f)
    }
    fn send_key(
        &mut self,
        h: trimasel_conversion::SessionHandle,
        key: trimasel_conversion::KeyStroke,
    ) -> trimasel_conversion::EngineResult<trimasel_conversion::ConversionState> {
        use std::sync::atomic::Ordering;
        let left = self.faults.on_key.load(Ordering::SeqCst);
        if left > 0 {
            self.faults.on_key.store(left - 1, Ordering::SeqCst);
            if left == 1 {
                self.inner.up.store(false, Ordering::SeqCst);
            }
        }
        self.inner.send_key(h, key)
    }
    fn send_action(
        &mut self,
        h: trimasel_conversion::SessionHandle,
        action: trimasel_conversion::EngineAction,
    ) -> trimasel_conversion::EngineResult<trimasel_conversion::ConversionState> {
        use std::sync::atomic::Ordering;
        use trimasel_conversion::EngineAction;
        let triggered = match action {
            EngineAction::Revert => self.faults.on_revert.swap(false, Ordering::SeqCst),
            EngineAction::Convert => self.faults.on_convert.swap(false, Ordering::SeqCst),
            EngineAction::Submit => self.faults.on_submit.swap(false, Ordering::SeqCst),
            EngineAction::SelectCandidate(_) => self
                .faults
                .on_select_candidate
                .swap(false, Ordering::SeqCst),
            EngineAction::TransliterateHalfAscii => {
                self.faults.on_half_ascii.swap(false, Ordering::SeqCst)
            }
            _ => false,
        };
        if triggered {
            self.inner.up.store(false, Ordering::SeqCst);
        }
        self.inner.send_action(h, action)
    }
    fn next_async_delay(
        &self,
        h: trimasel_conversion::SessionHandle,
    ) -> Option<trimasel_conversion::AsyncDelay> {
        self.inner.next_async_delay(h)
    }
    fn poll_async(
        &mut self,
        h: trimasel_conversion::SessionHandle,
    ) -> trimasel_conversion::EngineResult<Option<trimasel_conversion::ConversionState>> {
        self.inner.poll_async(h)
    }
    fn clear_user_history(&mut self) -> trimasel_conversion::EngineResult<()> {
        self.inner.clear_user_history()
    }
}

fn faulty_composer(
    backoff: Vec<Duration>,
    allow_restart: bool,
) -> (ModelessComposer<ResilientEngine>, FakeEngine, EngineFaults) {
    use std::sync::atomic::Ordering;
    let primary = FakeEngine::default();
    let (faulty, faults) = FaultyEngine::new(primary.clone());
    let resilient = ResilientEngine::new(Box::new(faulty), RestartPolicy { backoff });
    let mut c = ModelessComposer::new(resilient, OverrideStore::in_memory());
    c.engine_mut().start().unwrap();
    primary.allow_start.store(allow_restart, Ordering::SeqCst);
    (c, primary, faults)
}

#[test]
fn crash_during_replay_or_pinned_edit_flushes_composition_without_losing_keys() {
    use std::sync::atomic::Ordering;
    let make = faulty_composer;

    // 1. Degrading during `after_typing` replay (on context sync, revert, or a
    //    replayed key — even with a zero backoff that would otherwise restart
    //    mid-replay and drop the earlier keys).
    for mode in ["context", "revert", "mid_key", "last_key"] {
        let (mut c, _, faults) = make(vec![Duration::ZERO], true);
        let (_, st) = type_keys(&mut c, "githubnok");
        assert_eq!(st.preedit.text(), "githubのk", "{mode}");
        match mode {
            "context" => faults.on_context.store(true, Ordering::SeqCst),
            "revert" => faults.on_revert.store(true, Ordering::SeqCst),
            // Key 1 is `'a'` before split; replay sends `'n','o','k','a'` (keys 2..=5).
            "mid_key" => faults.on_key.store(3, Ordering::SeqCst),
            "last_key" => faults.on_key.store(5, Ordering::SeqCst),
            _ => unreachable!(),
        }
        let (committed, st) = type_keys(&mut c, "a");
        assert_eq!(committed, "githubnoka", "{mode}");
        assert!(st.is_idle(), "{mode}");
    }

    // 2. Degrading when Backspace clears the last kana of a split token while
    //    a pinned English prefix remains; clearing a standalone token keeps the
    //    previous language instead of calling `flush_degraded`.
    {
        let (mut c, primary, _) = make(vec![], false);
        type_keys(&mut c, "githubnoka");
        assert_eq!(press(&mut c, Key::Backspace).preedit.text(), "githubの");
        primary.up.store(false, Ordering::SeqCst);
        let st = press(&mut c, Key::Backspace);
        assert_eq!(st.committed.as_deref(), Some("github"));
        assert!(st.is_idle());
        assert_eq!(type_keys(&mut c, "x").0, "x");
    }
    {
        let (mut c, primary, _) = make(vec![Duration::ZERO], true);
        type_keys(&mut c, "ame");
        assert_eq!(press(&mut c, Key::Enter).committed.as_deref(), Some("あめ"));
        type_keys(&mut c, "k");
        primary.up.store(false, Ordering::SeqCst);
        let st = press(&mut c, Key::Backspace);
        assert_eq!(st.committed, None);
        assert!(st.is_idle());
        // Recovery preserves `previous == Japanese` so punctuation stays Japanese.
        let (_, st) = type_keys(&mut c, ".");
        assert_eq!(st.language, Some(TokenLanguage::Japanese));
    }

    // 3. Degrading when Backspace reopens a pinned English run.
    {
        let (mut c, primary, _) = make(vec![], false);
        type_keys(&mut c, "githubnoka");
        press(&mut c, Key::Backspace);
        assert_eq!(press(&mut c, Key::Backspace).preedit.text(), "github");
        primary.up.store(false, Ordering::SeqCst);
        let st = press(&mut c, Key::Backspace);
        assert_eq!(st.committed.as_deref(), Some("githu"));
        assert!(st.is_idle());
        assert_eq!(type_keys(&mut c, "x").0, "x");
    }

    // 4. Degrading when `英 / あ` reopens a pinned English run.
    {
        let (mut c, primary, _) = make(vec![], false);
        type_keys(&mut c, "githubnoka");
        press(&mut c, Key::Backspace);
        assert_eq!(press(&mut c, Key::Backspace).preedit.text(), "github");
        primary.up.store(false, Ordering::SeqCst);
        let st = c.toggle_language().unwrap();
        assert_eq!(st.committed.as_deref(), Some("github"));
        assert!(st.is_idle());
        assert!(c.store().is_empty());
        assert_eq!(type_keys(&mut c, "x").0, "x");
    }

    // 5. Degrading mid-replay, during Convert, or during Submit in
    //    `resolve_mixed` with zero backoff: stops immediately and flushes
    //    without restarting onto a partial or empty buffer.
    for (trigger, fault_key, on_convert, on_submit, expected) in [
        // `de` (keys 1..=2) fails on `'e'` -> entire token flushed as typed.
        (Key::Space, 2, false, false, "deworldnihairu"),
        // `de` fails on Convert -> entire token flushed as typed.
        (Key::Space, 0, true, false, "deworldnihairu"),
        // `de` fails on Submit -> entire token flushed as typed.
        (Key::Space, 0, false, true, "deworldnihairu"),
        // `de` converts to `で`, then `nihairu` (keys 3..=9) fails on `'i'`.
        (Key::Space, 4, false, false, "でworldnihairu"),
        (Key::Enter, 4, false, false, "でworldnihairu"),
    ] {
        let (mut c, _, faults) = make(vec![Duration::ZERO], true);
        let (_, st) = type_keys(&mut c, "deworldnihairu");
        assert_eq!(st.language, Some(TokenLanguage::Mixed));
        faults.on_key.store(fault_key, Ordering::SeqCst);
        faults.on_convert.store(on_convert, Ordering::SeqCst);
        faults.on_submit.store(on_submit, Ordering::SeqCst);
        let st = press(&mut c, trigger);
        assert_eq!(
            st.committed.as_deref(),
            Some(expected),
            "{trigger:?}@{fault_key}/{on_convert}/{on_submit}"
        );
        assert!(
            st.is_idle(),
            "{trigger:?}@{fault_key}/{on_convert}/{on_submit}"
        );
    }
}

#[test]
fn crash_before_follow_up_engine_call_flushes_composition() {
    use std::sync::atomic::Ordering;

    // 1. Navigation on an unmanaged non-Japanese token (standalone or after a
    //    pinned English prefix): crashing during `TransliterateHalfAscii` with
    //    zero backoff must flush the composition instead of restarting onto an
    //    empty session and dropping it.
    for typed in ["world", "githubno"] {
        let (mut c, _, faults) = faulty_composer(vec![Duration::ZERO], true);
        type_keys(&mut c, typed);
        faults.on_half_ascii.store(true, Ordering::SeqCst);
        let st = press(&mut c, Key::Left);
        assert_eq!(st.committed.as_deref(), Some(typed), "nav {typed}");
        assert!(st.is_idle(), "nav {typed}");
        assert!(st.consumed, "nav {typed}");
        // Next token restarts cleanly without carrying stale state.
        let (committed, st) = type_keys(&mut c, "ka");
        assert!(committed.is_empty(), "nav recover {typed}");
        assert_eq!(st.preedit.text(), "か", "nav recover {typed}");
    }
    {
        let (mut c, _, faults) = faulty_composer(vec![Duration::ZERO], true);
        type_keys(&mut c, "githubnoka");
        c.toggle_language().unwrap();
        faults.on_half_ascii.store(true, Ordering::SeqCst);
        let st = press(&mut c, Key::Left);
        assert_eq!(st.committed.as_deref(), Some("githubnoka"));
        assert!(st.is_idle());
        assert!(st.consumed);
        assert!(c.store().is_empty());
    }

    // 2. Typing after a context update: crashing during `sync_context` with
    //    zero backoff must flush the composition plus the new key instead of
    //    sending the key into a freshly restarted empty session.
    // 2a. Unmanaged composing token (`ka` + `n`) and with pinned prefix
    //     (`githubnoka` + `i`).
    for (initial, next, expected) in [("ka", "n", "kan"), ("githubnoka", "i", "githubnokai")] {
        let (mut c, _, faults) = faulty_composer(vec![Duration::ZERO], true);
        type_keys(&mut c, initial);
        c.set_context("prev", "");
        faults.on_context.store(true, Ordering::SeqCst);
        let st = press(&mut c, Key::Char(next.chars().next().unwrap()));
        assert_eq!(st.committed.as_deref(), Some(expected), "type {initial}");
        assert!(st.is_idle(), "type {initial}");
        assert!(st.consumed, "type {initial}");
        let (committed, st) = type_keys(&mut c, "ka");
        assert!(committed.is_empty(), "type recover {initial}");
        assert_eq!(st.preedit.text(), "か", "type recover {initial}");
    }
    // 2b. Converting token (`ame` -> Space -> `雨`, then `a`).
    {
        let (mut c, _, faults) = faulty_composer(vec![Duration::ZERO], true);
        type_keys(&mut c, "ame");
        assert_eq!(press(&mut c, Key::Space).preedit.text(), "雨");
        c.set_context("prev", "");
        faults.on_context.store(true, Ordering::SeqCst);
        let st = press(&mut c, Key::Char('a'));
        assert_eq!(st.committed.as_deref(), Some("amea"));
        assert!(st.is_idle());
        assert!(st.consumed);
    }
    // 2c. Idle (no composition): commits the key directly as ASCII, matching
    //     non-zero backoff.
    {
        let (mut c, _, faults) = faulty_composer(vec![Duration::ZERO], true);
        c.set_context("prev", "");
        faults.on_context.store(true, Ordering::SeqCst);
        let st = press(&mut c, Key::Char('a'));
        assert_eq!(st.committed.as_deref(), Some("a"));
        assert!(st.is_idle());
        assert!(st.consumed);
    }

    // 3. Converting (`Space`) after a context update: crashing during
    //    `sync_context` with zero backoff must flush the composition (including
    //    any pinned prefix) instead of restarting onto an empty session.
    for (initial, already_converting) in [("ame", false), ("ame", true), ("githubnoka", false)] {
        let (mut c, _, faults) = faulty_composer(vec![Duration::ZERO], true);
        type_keys(&mut c, initial);
        if already_converting {
            assert_eq!(press(&mut c, Key::Space).preedit.text(), "雨");
        }
        c.set_context("prev", "");
        faults.on_context.store(true, Ordering::SeqCst);
        let st = press(&mut c, Key::Space);
        assert_eq!(
            st.committed.as_deref(),
            Some(initial),
            "convert {initial} already_converting={already_converting}"
        );
        assert!(
            st.is_idle(),
            "convert {initial} already_converting={already_converting}"
        );
        assert!(
            st.consumed,
            "convert {initial} already_converting={already_converting}"
        );
        let (committed, st) = type_keys(&mut c, "ka");
        assert!(committed.is_empty());
        assert_eq!(st.preedit.text(), "か");
    }

    // 4. Committing Japanese (`Enter`) after a context update: crashing during
    //    `sync_context` with zero backoff must flush raw keys (including any
    //    pinned prefix) without learning a manual override.
    for initial in ["ame", "githubnoka"] {
        let (mut c, _, faults) = faulty_composer(vec![Duration::ZERO], true);
        type_keys(&mut c, initial);
        c.set_context("prev", "");
        faults.on_context.store(true, Ordering::SeqCst);
        let st = press(&mut c, Key::Enter);
        assert_eq!(st.committed.as_deref(), Some(initial), "enter {initial}");
        assert!(st.is_idle(), "enter {initial}");
        assert!(st.consumed, "enter {initial}");
        // Flush resets `previous` to English, so a trailing `.` starts English.
        let (_, st) = type_keys(&mut c, ".");
        assert_eq!(st.language, Some(TokenLanguage::English), "enter {initial}");
    }
    {
        let (mut c, _, faults) = faulty_composer(vec![Duration::ZERO], true);
        type_keys(&mut c, "world");
        c.toggle_language().unwrap();
        c.set_context("prev", "");
        faults.on_context.store(true, Ordering::SeqCst);
        let st = press(&mut c, Key::Enter);
        assert_eq!(st.committed.as_deref(), Some("world"));
        assert!(st.is_idle());
        assert!(st.consumed);
        assert!(c.store().is_empty());
    }

    // 5. Selecting an engine candidate: crashing during `SelectCandidate` with
    //    zero backoff must not restart before `Submit` and silently drop the
    //    composition or falsely record a manual override.
    for (initial, toggle) in [("ame", false), ("githubnoka", false), ("world", true)] {
        let (mut c, _, faults) = faulty_composer(vec![Duration::ZERO], true);
        type_keys(&mut c, initial);
        if toggle {
            c.toggle_language().unwrap();
        }
        let converting = press(&mut c, Key::Space);
        let cid = converting
            .candidates
            .iter()
            .find_map(|cand| match cand.id {
                ViewCandidateId::Engine(id) => Some(id),
                _ => None,
            })
            .expect("converting state offers an engine candidate");
        faults.on_select_candidate.store(true, Ordering::SeqCst);
        let st = c.select(ViewCandidateId::Engine(cid)).unwrap();
        assert_eq!(st.committed.as_deref(), Some(initial), "select {initial}");
        assert!(st.is_idle(), "select {initial}");
        assert!(st.consumed, "select {initial}");
        assert!(c.store().is_empty(), "select no-learn {initial}");
        let (committed, st) = type_keys(&mut c, "ka");
        assert!(committed.is_empty(), "select recover {initial}");
        assert_eq!(st.preedit.text(), "か", "select recover {initial}");
    }
}

#[test]
fn laughter_keeps_the_reading_and_each_typed_w() {
    for (raw, shown, committed) in [
        ("sugoiw", "すごいw", "すごいw"),
        ("sugoiwww", "すごいwww", "すごいwww"),
        ("wakattaww", "わかったww", "分かったww"),
        ("nihonngowww", "にほんごwww", "にほんごwww"),
        ("sugoiwa", "すごいわ", "すごいわ"),
    ] {
        let (mut c, _) = composer();
        let (early, st) = type_keys(&mut c, raw);
        assert!(early.is_empty());
        assert_eq!(st.preedit.text(), shown, "{raw}");
        assert_eq!(
            press(&mut c, Key::Enter).committed.as_deref(),
            Some(committed),
            "{raw}"
        );
    }
}

#[test]
fn laughter_keeps_japanese_context_and_can_be_undone() {
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "sugoiwww");
    assert_eq!(st.candidates[0].text, "すごいwww");
    assert_eq!(press(&mut c, Key::Backspace).preedit.text(), "すごいww");
    assert_eq!(
        press(&mut c, Key::Space).committed.as_deref(),
        Some("すごいww ")
    );
    let (_, st) = type_keys(&mut c, "no");
    assert_eq!(st.language, Some(TokenLanguage::Japanese));
    c.revert().unwrap();
    for preceding in ["すごいw ", "最高www！"] {
        c.set_context(preceding, "");
        let (_, st) = type_keys(&mut c, "no");
        assert_eq!(st.language, Some(TokenLanguage::Japanese), "{preceding}");
        c.revert().unwrap();
    }
    c.set_context("すごい www ", "");
    let (_, st) = type_keys(&mut c, "no");
    assert_eq!(st.language, Some(TokenLanguage::English));
}

#[test]
fn choosing_the_shown_reading_keeps_laughter_and_japanese_context() {
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "wakattaww");
    assert_eq!(st.candidates[0].text, "わかったww");
    let chosen = c.select(st.candidates[0].id).unwrap();
    assert_eq!(chosen.committed.as_deref(), Some("わかったww"));
    assert_eq!(
        type_keys(&mut c, "no").1.language,
        Some(TokenLanguage::Japanese)
    );
}

#[test]
fn a_learned_english_choice_can_override_laughter() {
    let (mut c, _) = composer();
    let (_, st) = type_keys(&mut c, "sugoiwww");
    assert_eq!(st.preedit.text(), "すごいwww");
    assert_eq!(c.toggle_language().unwrap().preedit.text(), "sugoiwww");
    assert_eq!(
        press(&mut c, Key::Enter).committed.as_deref(),
        Some("sugoiwww")
    );
    let (_, st) = type_keys(&mut c, "sugoiwww");
    assert_eq!(st.preedit.text(), "sugoiwww");
    assert_eq!(st.reason, Some(Reason::Learned));
}

#[test]
fn japanese_words_keep_a_trailing_heart_or_smile() {
    for (raw, shown, committed) in [
        ("suki<3", "すき<3", "すき<3"),
        ("suki~<3", "すき～<3", "すき～<3"),
        ("kawaii(^o^)", "かわいい(^o^)", "かわいい(^o^)"),
        ("kawaii~(^o^)", "かわいい～(^o^)", "かわいい～(^o^)"),
        ("wakatta(^o^)", "わかった(^o^)", "分かった(^o^)"),
        ("e~to<3", "え～と<3", "え～と<3"),
        ("ko-hi-<3", "こーひー<3", "こーひー<3"),
        ("a(^o^)", "あ(^o^)", "あ(^o^)"),
    ] {
        let (mut c, _) = composer();
        let (early, st) = type_keys(&mut c, raw);
        assert!(early.is_empty());
        assert_eq!(st.preedit.text(), shown, "{raw}");
        assert_eq!(
            press(&mut c, Key::Enter).committed.as_deref(),
            Some(committed),
            "{raw}"
        );
    }
}

#[test]
fn comparisons_english_and_other_suffixes_stay_literal() {
    for raw in [
        "i<3",
        "a<3",
        "n<3",
        "x<3",
        "suki<30",
        "suki<3desu",
        "suki~<3<3",
        "hello<3",
        "hello~(^o^)",
        "suki~(^^)",
        "suki~(T_T)",
        "suki~^_^",
        "suki~<3!",
        "suki~~<3",
        "<3",
        "(^o^)",
    ] {
        let (mut c, _) = composer();
        let (_, st) = type_keys(&mut c, raw);
        assert_eq!(st.preedit.text(), raw, "{raw}");
        assert_eq!(
            press(&mut c, Key::Enter).committed.as_deref(),
            Some(raw),
            "{raw}"
        );
    }
}

#[test]
fn chat_sequence_evaluation() {
    let mut seen: std::collections::HashSet<_> = [
        include_str!("data/mixed_eval.tsv"),
        include_str!("data/chat_eval.tsv"),
        include_str!("data/switch_eval.tsv"),
        include_str!("data/boundary_eval.tsv"),
    ]
    .into_iter()
    .flat_map(str::lines)
    .filter(|s| !s.is_empty() && !s.starts_with('#'))
    .map(|s| s.split('\t').nth(2).unwrap().to_ascii_lowercase())
    .collect();
    let mut totals = [0; 3];
    let mut hits = [0; 3];
    let mut full_lines = 0;
    for line in include_str!("data/sequence_eval.tsv")
        .lines()
        .filter(|s| !s.starts_with('#'))
    {
        let (raw, expected) = line.split_once('\t').unwrap();
        assert_eq!(raw.split(' ').count(), 4);
        assert_eq!(expected.split(' ').count(), 4);

        // Keep the actual commit as context even when it missed the target.
        let (mut c, _) = composer();
        let mut complete = true;
        for (keys, want) in raw.split(' ').zip(expected.split(' ')) {
            assert!(!keys.is_empty() && keys.is_ascii() && !want.is_empty());
            assert!(seen.insert(keys.to_ascii_lowercase()), "duplicate {keys}");
            let group = if want.is_ascii() {
                0
            } else if want.chars().any(|ch| ch.is_ascii()) {
                1
            } else {
                2
            };
            totals[group] += 1;
            let (mut got, _) = type_keys(&mut c, keys);
            let state = press(&mut c, Key::Enter);
            assert!(state.consumed && state.is_idle(), "failed to commit {keys}");
            got.push_str(state.committed.as_deref().unwrap_or_default());
            if got == want {
                hits[group] += 1;
            } else {
                complete = false;
                println!("{keys}: expected {want}, got {got}");
                // The two baseline misses stayed entirely ASCII. An improvement
                // on one of them must not hide a regression on a different word.
                assert!(
                    matches!(keys, "pinkno" | "ticketno") && got == keys,
                    "{line}"
                );
            }
        }
        full_lines += usize::from(complete);
    }
    println!("ASCII, mixed, kana: {hits:?} / {totals:?}, full lines {full_lines}");
    assert_eq!(totals, [16, 16, 32]);
}
