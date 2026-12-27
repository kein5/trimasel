//! End-to-end conversion tests through `ConversionEngine` against a real
//! bundle (see `common/mod.rs` for the environment variables).
#![cfg(windows)]

mod common;

use std::time::Duration;

use trimasel_conversion::{
    ConversionEngine, ConversionState, EngineAction, EngineFlavor, EngineHealth, Key,
    SegmentDirection, SessionHandle, ZenzSettings,
};

fn type_text(e: &mut dyn ConversionEngine, s: SessionHandle, text: &str) -> ConversionState {
    let mut last = ConversionState::default();
    for c in text.chars() {
        last = e.send_key(s, c.into()).expect("send_key");
        assert!(last.consumed, "key {c:?} not consumed");
    }
    last
}

fn reading_len(state: &ConversionState, segment: usize) -> usize {
    let seg = &state.preedit.segments[segment];
    seg.reading.as_deref().unwrap_or(&seg.text).chars().count()
}

/// The caller-side scenario shared by the Mozkey and upstream tests. It
/// uses only the `ConversionEngine` trait, so the D14 switch test proves
/// that callers need no change when the backend flavor changes.
pub fn exercise(e: &mut dyn ConversionEngine) {
    assert_eq!(e.health(), EngineHealth::Ready);
    assert!(e.capabilities().kana_kanji);
    let s = e.create_session().expect("create_session");

    // Romaji preedit.
    let st = type_text(e, s, "kisha");
    assert_eq!(st.preedit.text(), "きしゃ");
    assert!(st.committed.is_none());

    // Candidate list (first Space converts, second opens the list).
    let st = e.send_action(s, EngineAction::Convert).unwrap();
    assert_eq!(st.preedit.focused_segment(), Some(0));
    let st = e.send_key(s, Key::Space.into()).unwrap();
    let list = st.candidates.expect("candidate list after second Space");
    assert!(list.candidates.len() >= 2, "{list:?}");
    assert!(list.total >= list.candidates.len());
    let pick = list.candidates[1].clone();

    // Commit a chosen candidate.
    let st = e.commit_candidate(s, pick.id).unwrap();
    assert_eq!(st.committed.as_deref(), Some(pick.text.as_str()));
    assert!(st.is_idle(), "{st:?}");

    // A repeated selection after commit must not insert the text again.
    let repeated = e.commit_candidate(s, pick.id).unwrap();
    assert!(repeated.committed.is_none());
    assert!(repeated.is_idle());

    // Multi-segment conversion, focus move, and resize.
    type_text(e, s, "kyouhaiitenkidesu");
    let st = e.send_action(s, EngineAction::Convert).unwrap();
    assert!(st.preedit.segments.len() >= 2, "{:?}", st.preedit);
    assert_eq!(st.preedit.focused_segment(), Some(0));
    let first_len = reading_len(&st, 0);
    let st = e
        .send_action(s, EngineAction::MoveSegment(SegmentDirection::Right))
        .unwrap();
    assert_eq!(st.preedit.focused_segment(), Some(1));
    let st = e
        .send_action(s, EngineAction::MoveSegment(SegmentDirection::Left))
        .unwrap();
    assert_eq!(st.preedit.focused_segment(), Some(0));
    let st = e.send_action(s, EngineAction::ResizeSegment(-1)).unwrap();
    assert_eq!(reading_len(&st, 0), first_len - 1, "{:?}", st.preedit);
    let st = e.send_action(s, EngineAction::ResizeSegment(1)).unwrap();
    assert_eq!(reading_len(&st, 0), first_len, "{:?}", st.preedit);

    // Revert discards the composition without committing.
    let st = e.revert(s).unwrap();
    assert!(st.committed.is_none());
    assert!(st.is_idle(), "{st:?}");

    // Context and reset.
    e.set_context(s, "新聞の", "").unwrap();
    type_text(e, s, "kisha");
    let st = e.reset(s).unwrap();
    assert!(st.committed.is_none());
    assert!(st.is_idle(), "{st:?}");

    // Enter with no composition is left to the caller.
    let st = e.send_key(s, Key::Enter.into()).unwrap();
    assert!(!st.consumed);

    e.delete_session(s).unwrap();
}

#[test]
#[ignore = "requires TRIMASEL_TEST_MOZKEY_DIR"]
fn mozkey_conversion_flow() {
    let _g = common::serial();
    let dir = common::mozkey_bundle();
    let profile = common::TestProfile::new("flow");
    let mut engine = common::backend(EngineFlavor::Mozkey, dir, &profile);
    engine.start().expect("start");
    // Check what the server persisted after applying its own defaults.
    use prost::Message;
    use trimasel_mozc::proto::mozc::config::Config;
    let bytes = std::fs::read(profile.0.join("config1.db")).unwrap();
    let config = Config::decode(bytes.as_slice()).unwrap();
    assert_eq!(config.enable_english_input_exceptions, Some(false));
    assert_eq!(config.auto_update_english_presets, Some(false));
    assert_eq!(config.enable_external_dictionary, Some(false));
    exercise(&mut engine);
    engine.stop();
}

/// Commits the reading `romaji` after `preceding` with Zenz on, following
/// the server's callbacks until Zenz has finished.
fn zenz_commit(e: &mut dyn ConversionEngine, preceding: &str, romaji: &str) -> String {
    let s = e.create_session().unwrap();
    e.set_context(s, preceding, "").unwrap();
    type_text(e, s, romaji);
    let settled = e.settle_async(s, Duration::from_secs(8)).unwrap();
    let applied = settled.as_ref().is_some_and(|st| st.zenz_applied);
    let st = e.send_key(s, Key::Enter.into()).unwrap();
    e.delete_session(s).unwrap();
    let out = st.committed.unwrap_or_default();
    eprintln!("{preceding} + {romaji} -> {out} (zenz applied: {applied})");
    out
}

#[test]
#[ignore = "requires TRIMASEL_TEST_MOZKEY_DIR and a verified Zenz model"]
fn mozkey_zenz_uses_preceding_text() {
    let _g = common::serial();
    let dir = common::mozkey_bundle();
    let profile = common::TestProfile::new("zenz");
    let mut cfg = common::config(EngineFlavor::Mozkey, dir, &profile);
    assert!(
        cfg.zenz_model.is_some(),
        "supply TRIMASEL_TEST_GGUF or a local test model"
    );
    cfg.zenz = ZenzSettings {
        enabled: true,
        ..cfg.zenz
    };
    let mut engine = trimasel_mozc::WindowsMozcBackend::windows(cfg);
    engine.start().expect("start");
    assert!(engine.capabilities().zenz_rescoring);
    assert!(!engine.zenz().unwrap().zenz_settings().feedback_learning);

    // Warm up the scorer and model (the first request can time out while
    // the model loads).
    let t0 = std::time::Instant::now();
    while zenz_commit(&mut engine, "淹れたてのお茶が", "atsui") != "熱い"
        && t0.elapsed() < Duration::from_secs(60)
    {
        std::thread::sleep(Duration::from_millis(500));
    }
    eprintln!("Zenz warm-up took {:?}", t0.elapsed());

    // The same reading gives different words depending only on the
    // preceding text (V3 rows 12 and 13).
    let hot_tea = zenz_commit(&mut engine, "淹れたてのお茶が", "atsui");
    let hot_day = zenz_commit(&mut engine, "今日は気温が高くて", "atsui");
    assert_eq!(hot_tea, "熱い");
    assert_eq!(hot_day, "暑い");

    // Feedback learning stays off: nothing is written to the profile.
    assert!(!profile.0.join("zenz_feedback.tsv").exists());
    engine.stop();
}

#[test]
#[ignore = "requires TRIMASEL_TEST_UPSTREAM_MOZC_DIR"]
fn upstream_mozc_switch_needs_no_caller_change() {
    let _g = common::serial();
    let upstream = common::upstream_bundle();
    let profile = common::TestProfile::new("upstream");
    // Only the configuration differs; `exercise` is the same caller code
    // used for Mozkey.
    let mut engine = common::backend(EngineFlavor::UpstreamMozc, upstream, &profile);
    engine.start().expect("start");
    assert!(!engine.capabilities().zenz_rescoring);
    assert!(engine.zenz().is_none());
    exercise(&mut engine);
    engine.stop();
}

// Use fresh profiles and the same GGUF for each run. Only synthetic test
// inputs belong here. The old engine uses its normal live-correction path.
fn compare_cases(flavor: EngineFlavor, enabled: bool) -> Vec<String> {
    let profile = common::TestProfile::new("homophones");
    let dir = if flavor == EngineFlavor::Mozkey {
        common::mozkey_bundle()
    } else {
        common::upstream_bundle()
    };
    let mut cfg = common::config_without_model(flavor, dir, &profile);
    if enabled {
        use trimasel_models::{ModelStore, ZENZ_V3_2_SMALL};
        let file =
            std::env::var_os("TRIMASEL_TEST_GGUF").expect("provide the consented test model");
        let store = ModelStore::new(profile.0.parent().unwrap().join("models"));
        let model = store
            .install_from_file(&ZENZ_V3_2_SMALL, std::path::Path::new(&file))
            .unwrap();
        cfg.zenz_model = Some(model.path().to_owned());
        cfg.zenz.enabled = true;
    }
    let mut engine = trimasel_mozc::WindowsMozcBackend::windows(cfg);
    engine.start().unwrap();
    if enabled && flavor == EngineFlavor::Mozkey {
        // Exclude initial model loading from the baseline, as in the V3 test.
        let start = std::time::Instant::now();
        while zenz_commit(&mut engine, "淹れたてのお茶が", "atsui") != "熱い" {
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "baseline warm-up failed"
            );
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    let mut rows = Vec::new();
    let mut applied = false;
    for line in include_str!("data/homophones.tsv").lines() {
        let mut case = line.split('\t');
        let romaji = case.next().unwrap();
        let reading = case.next().unwrap();
        let left = case.next().unwrap();
        let s = engine.create_session().unwrap();
        engine.set_context(s, left, "").unwrap();
        let mut state = type_text(&mut engine, s, romaji);
        if !enabled || flavor == EngineFlavor::UpstreamMozc {
            assert_eq!(state.preedit.text(), reading);
            state = engine.send_action(s, EngineAction::Convert).unwrap();
        }
        if let Some(update) = engine.settle_async(s, Duration::from_secs(10)).unwrap() {
            state = update;
        }
        assert!(engine.next_async_delay(s).is_none());
        applied |= state.zenz_applied;
        let committed = engine
            .send_key(s, Key::Enter.into())
            .unwrap()
            .committed
            .unwrap();
        assert_eq!(committed, state.preedit.text());
        let top: Vec<_> = state
            .candidates
            .iter()
            .flat_map(|list| &list.candidates)
            .take(5)
            .map(|c| &c.text)
            .collect();
        eprintln!(
            "{flavor:?}\t{enabled}\t{line}\t{committed}\t{top:?}\t{:?}",
            state.preedit.segments
        );
        rows.push(committed);
        engine.delete_session(s).unwrap();
    }
    engine.stop();
    assert!(
        !enabled || applied,
        "no successful Zenz correction in {flavor:?}"
    );
    rows
}

#[test]
#[ignore = "requires both Windows bundles and TRIMASEL_TEST_GGUF"]
fn upstream_candidate_quality_against_mozkey() {
    let _guard = common::serial();
    let mut regressions = Vec::new();
    for enabled in [false, true] {
        let old = compare_cases(EngineFlavor::Mozkey, enabled);
        let new = compare_cases(EngineFlavor::UpstreamMozc, enabled);
        for (index, case) in include_str!("data/homophones.tsv").lines().enumerate() {
            let expected = case.rsplit('\t').next().unwrap();
            if (old[index] == expected || (enabled && index < 2)) && new[index] != expected {
                regressions.push((enabled, case, old[index].clone(), new[index].clone()));
            }
        }
        if enabled {
            assert_eq!(
                &old[..2],
                ["熱い", "暑い"],
                "baseline must reproduce the control pair"
            );
        }
    }
    assert!(regressions.is_empty(), "{regressions:?}");
}
