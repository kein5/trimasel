//! End-to-end conversion tests through `ConversionEngine` against a real
//! bundle (see `common/mod.rs` for the environment variables).
#![cfg(windows)]

mod common;
#[path = "common/homophones.rs"]
mod homophones;
use homophones::Selection;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use trimasel_conversion::{
    ConversionEngine, ConversionState, EngineAction, EngineFlavor, EngineHealth, Key,
    SegmentDirection, SessionHandle, ZenzSettings,
};
use trimasel_mozc::proto::mozc::commands::Output;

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

// The comparison only needs status from the current reading. Never keep
// the server's free-form diagnostic or the rest of a response in this record.
#[derive(Debug, Default, PartialEq, Eq)]
struct MozkeyPreview {
    saw_pending: bool,
    last_code: Option<&'static str>,
    /// First non-pending reply after the most recent pending reply.
    completion: Option<&'static str>,
}

impl MozkeyPreview {
    fn after_wait(&self) -> &'static str {
        if self.saw_pending {
            self.completion.unwrap_or("pending")
        } else {
            "not_seen"
        }
    }
}

#[derive(Clone, Default)]
struct ScorerTrace {
    pending: Arc<AtomicBool>,
    pipe_open_error: Arc<AtomicBool>,
    preview: Option<Arc<Mutex<MozkeyPreview>>>,
    replies: Arc<Mutex<homophones::SpaceReplies>>,
}

impl ScorerTrace {
    fn comparison() -> Self {
        Self {
            preview: Some(Arc::default()),
            ..Self::default()
        }
    }

    fn take_preview(&self) -> MozkeyPreview {
        let preview = self.preview.as_ref().expect("comparison trace");
        std::mem::take(&mut *preview.lock().unwrap())
    }

    fn take_replies(&self) -> homophones::SpaceReplies {
        std::mem::take(&mut *self.replies.lock().unwrap())
    }

    fn record(&self, output: &Output) {
        let pending = output.zenz_live_correction_pending();
        self.pending.store(pending, Ordering::Relaxed);
        const CODES: &[&str] = &[
            "pipe_open_failed",
            "pipe_open_timeout",
            "pipe_write_timeout",
            "pipe_read_header_timeout",
            "pipe_read_payload_timeout",
            "winhttp_receive_response_failed_12002",
            "server_loading",
            "server_start_failed",
            "server_exited",
            "zenz_async_timeout",
            "zenz_async_poll_exhausted",
            "zenz_deferred_presentation_timeout",
            "same_as_mozc",
        ];
        let code = CODES
            .iter()
            .copied()
            .find(|&known| output.zenz_live_correction_debug.as_deref() == Some(known));
        if matches!(code, Some("pipe_open_failed" | "pipe_open_timeout")) {
            self.pipe_open_error.store(true, Ordering::Relaxed);
        }
        if let Some(preview) = &self.preview {
            self.replies.lock().unwrap().record(output);
            let mut preview = preview.lock().unwrap();
            if pending {
                preview.saw_pending = true;
                preview.completion = None;
            } else if preview.saw_pending && preview.completion.is_none() {
                // A previous code (e.g. server_loading) is not the outcome.
                // Store only fixed labels, even for an unknown diagnostic.
                preview.completion = Some(match output.zenz_live_correction_debug.as_deref() {
                    None | Some("") => "no_code",
                    Some(_) => code.unwrap_or("unrecognized"),
                });
            }
            preview.last_code = code.or(preview.last_code);
        } else if let Some(code) = code {
            eprintln!("Zenz scorer: {code}");
        }
    }
}

impl trimasel_platform::IpcTransport for ScorerTrace {
    fn round_trip(
        &self,
        endpoint: &str,
        request: &[u8],
        expected_server_pid: Option<u32>,
        timeout: Duration,
    ) -> Result<Vec<u8>, trimasel_platform::TransportError> {
        use prost::Message;
        use trimasel_platform::windows::NamedPipeTransport;

        let bytes =
            NamedPipeTransport.round_trip(endpoint, request, expected_server_pid, timeout)?;
        if let Ok(output) = Output::decode(bytes.as_slice()) {
            self.record(&output);
        }
        Ok(bytes)
    }
}

/// Commits the reading `romaji` after `preceding` with Zenz on, following
/// the server's callbacks until Zenz has finished.
fn zenz_commit(e: &mut dyn ConversionEngine, preceding: &str, romaji: &str) -> (String, bool) {
    let s = e.create_session().unwrap();
    e.set_context(s, preceding, "").unwrap();
    type_text(e, s, romaji);
    let settled = e.settle_async(s, Duration::from_secs(8)).unwrap();
    let applied = settled.as_ref().is_some_and(|st| st.zenz_applied);
    let st = e.send_key(s, Key::Enter.into()).unwrap();
    e.delete_session(s).unwrap();
    let out = st.committed.unwrap_or_default();
    eprintln!("{preceding} + {romaji} -> {out} (zenz applied: {applied})");
    (out, applied)
}

// Snapshot only the test job. A process may exit between enumeration and
// lookup, so an incomplete snapshot cannot establish absence.
fn scorer_presence(pids: &[u32]) -> &'static str {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };

    let mut complete = !pids.is_empty();
    let mut path = vec![0u16; 32768];
    for &pid in pids {
        let mut len = path.len() as u32;
        // SAFETY: The query uses a writable buffer of len UTF-16 units.
        // Each non-null process handle is owned here and closed once.
        let ok = unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                complete = false;
                continue;
            }
            let ok = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut len);
            CloseHandle(handle);
            ok
        };
        if ok == 0 {
            complete = false;
            continue;
        }
        let image = String::from_utf16_lossy(&path[..len as usize]);
        if image
            .rsplit('\\')
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case("mozc_zenz_scorer.exe"))
        {
            return "present";
        }
    }
    if complete { "absent" } else { "unknown" }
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
    let trace = ScorerTrace::default();
    let mut engine = trimasel_mozc::MozcIpcBackend::new(
        cfg,
        trimasel_platform::windows::JobObjectSupervisor::new(),
        trace.clone(),
    );
    engine.start().expect("start");
    assert!(engine.capabilities().zenz_rescoring);
    assert!(!engine.zenz().unwrap().zenz_settings().feedback_learning);

    // Warm up the scorer and model (the first request can time out while
    // the model loads).
    let t0 = std::time::Instant::now();
    for attempt in 1.. {
        trace.pipe_open_error.store(false, Ordering::Relaxed);
        let (text, applied) = zenz_commit(&mut engine, "淹れたてのお茶が", "atsui");
        let pipe_open_error = trace.pipe_open_error.load(Ordering::Relaxed);
        let scorer = scorer_presence(&engine.supervised_pids());
        eprintln!(
            "Zenz warm-up attempt {attempt}: pipe_open_error={pipe_open_error} scorer={scorer}"
        );
        if applied {
            assert_eq!(text, "熱い");
            break;
        }
        assert_eq!(text, "暑い");
        assert!(
            t0.elapsed() < Duration::from_secs(60),
            "Zenz did not warm up"
        );
        std::thread::sleep(Duration::from_millis(500));
    }
    eprintln!("Zenz warm-up took {:?}", t0.elapsed());

    // The same reading gives different words depending only on the
    // preceding text (V3 rows 12 and 13).
    let (hot_tea, _) = zenz_commit(&mut engine, "淹れたてのお茶が", "atsui");
    let (hot_day, _) = zenz_commit(&mut engine, "今日は気温が高くて", "atsui");
    assert_eq!(hot_tea, "熱い");
    assert_eq!(hot_day, "暑い");

    // Feedback learning stays off: nothing is written to the profile.
    assert!(!profile.0.join("zenz_feedback.tsv").exists());
    engine.stop();
}

#[test]
#[ignore = "requires TRIMASEL_TEST_MOZKEY_DIR and a verified Zenz model"]
fn mozkey_zenz_revert_discards_pending_correction() {
    let _g = common::serial();
    let profile = common::TestProfile::new("zenz-revert");
    let mut cfg = common::config(EngineFlavor::Mozkey, common::mozkey_bundle(), &profile);
    assert!(cfg.zenz_model.is_some(), "supply a verified Zenz model");
    cfg.zenz.enabled = true;
    let trace = ScorerTrace::default();
    let mut engine = trimasel_mozc::MozcIpcBackend::new(
        cfg,
        trimasel_platform::windows::JobObjectSupervisor::new(),
        trace.clone(),
    );
    engine.start().unwrap();
    let s = engine.create_session().unwrap();
    engine.set_context(s, "淹れたてのお茶が", "").unwrap();
    type_text(&mut engine, s, "atsui");

    // The first callback may only start live conversion. Wait for Mozkey
    // itself to report an outstanding Zenz correction before reverting.
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    while !trace.pending.load(Ordering::Relaxed) {
        let delay = engine.next_async_delay(s).expect("no pending Zenz request");
        assert!(std::time::Instant::now() + delay <= deadline);
        std::thread::sleep(delay);
        engine.poll_async(s).unwrap();
    }
    let cleared = engine.revert(s).unwrap();
    assert!(cleared.preedit.text().is_empty());
    assert!(cleared.committed.is_none());
    assert!(engine.next_async_delay(s).is_none());

    let reading = type_text(&mut engine, s, "nihongo");
    assert_eq!(reading.preedit.text(), "にほんご");
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    while let Some(delay) = engine.next_async_delay(s) {
        assert!(std::time::Instant::now() + delay <= deadline);
        std::thread::sleep(delay);
        if let Some(update) = engine.poll_async(s).unwrap() {
            assert!(update.committed.is_none());
            assert!(matches!(
                update.preedit.text().as_str(),
                "にほんご" | "日本語"
            ));
        }
    }
    let result = engine.send_key(s, Key::Enter.into()).unwrap();
    assert_eq!(result.committed.as_deref(), Some("日本語"));
    assert!(engine.next_async_delay(s).is_none());
    engine.delete_session(s).unwrap();
    engine.stop();
}

fn type_recovery_reading(engine: &mut dyn ConversionEngine, s: SessionHandle) {
    engine.set_context(s, "淹れたてのお茶が", "").unwrap();
    for c in "atsui".chars() {
        let state = engine.send_key(s, c.into()).unwrap();
        assert!(state.consumed);
        assert!(state.committed.is_none());
    }
}

// Inspect every update: settle_async returns only the last one and could
// hide an extra commit while the scorer starts.
fn commit_recovery_reading(engine: &mut dyn ConversionEngine, s: SessionHandle) -> bool {
    type_recovery_reading(engine, s);
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    let mut applied = false;
    while let Some(delay) = engine.next_async_delay(s) {
        assert!(std::time::Instant::now() + delay <= deadline);
        std::thread::sleep(delay);
        if let Some(update) = engine.poll_async(s).unwrap() {
            assert!(update.committed.is_none());
            applied |= update.zenz_applied;
        }
    }
    let result = engine.send_key(s, Key::Enter.into()).unwrap();
    let expected = if applied { "熱い" } else { "暑い" };
    assert_eq!(result.committed.as_deref(), Some(expected));
    assert!(result.preedit.text().is_empty());
    assert!(engine.next_async_delay(s).is_none());
    eprintln!("Zenz recovery commit: {expected} (zenz applied: {applied})");
    applied
}

#[test]
#[ignore = "requires TRIMASEL_TEST_MOZKEY_DIR and a verified Zenz model"]
fn mozkey_zenz_recovers_when_scorer_becomes_available() {
    let _g = common::serial();
    let source = common::mozkey_bundle();
    let profile = common::TestProfile::new("zenz-recovery");
    let mut cfg = common::config(EngineFlavor::Mozkey, source.clone(), &profile);
    assert!(cfg.zenz_model.is_some(), "supply a verified Zenz model");
    cfg.zenz.enabled = true;

    // Never move executables out of the supplied bundle.
    let staged = profile.0.parent().unwrap().join("bundle");
    std::fs::create_dir(&staged).unwrap();
    for name in [
        trimasel_mozc::LAUNCHER_EXE,
        "mozc_server.exe",
        "llama-server.exe",
    ] {
        std::fs::copy(source.join(name), staged.join(name)).unwrap();
    }
    cfg.server_dir = staged.clone();
    let trace = ScorerTrace::default();
    let mut engine = trimasel_mozc::MozcIpcBackend::new(
        cfg,
        trimasel_platform::windows::JobObjectSupervisor::new(),
        trace.clone(),
    );
    engine.start().unwrap();
    let pid = engine.server_pid().unwrap();
    let session = engine.create_session().unwrap();
    trace.pipe_open_error.store(false, Ordering::Relaxed);
    assert!(!commit_recovery_reading(&mut engine, session));
    assert!(
        trace.pipe_open_error.load(Ordering::Relaxed),
        "expected a scorer pipe error"
    );
    eprintln!(
        "Zenz without scorer: scorer={}",
        scorer_presence(&engine.supervised_pids())
    );

    let scorer = "mozc_zenz_scorer.exe";
    std::fs::copy(source.join(scorer), staged.join(scorer)).unwrap();
    // Each attempt is a new conversion. Mozkey throttles launches and the
    // scorer can still be loading the model on the next request.
    let start = std::time::Instant::now();
    loop {
        let applied = commit_recovery_reading(&mut engine, session);
        eprintln!(
            "Zenz recovery: scorer={}",
            scorer_presence(&engine.supervised_pids())
        );
        if applied {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "scorer did not recover"
        );
        std::thread::sleep(Duration::from_millis(500));
    }
    assert_eq!(engine.server_pid(), Some(pid));
    engine.delete_session(session).unwrap();
    engine.stop();
}

fn enable_test_model(cfg: &mut trimasel_mozc::MozcBackendConfig) {
    use trimasel_models::{ModelStore, ZENZ_V3_2_SMALL};
    let file = std::env::var_os("TRIMASEL_TEST_GGUF").expect("provide the consented test model");
    let store = ModelStore::new(cfg.profile_dir.parent().unwrap().join("models"));
    let model = store
        .install_from_file(&ZENZ_V3_2_SMALL, std::path::Path::new(&file))
        .unwrap();
    cfg.zenz_model = Some(model.path().to_owned());
    cfg.zenz.enabled = true;
}

#[test]
#[ignore = "requires the upstream bundle with its local scorer and TRIMASEL_TEST_GGUF"]
fn upstream_zenz_recovers_when_scorer_becomes_available() {
    let _guard = common::serial();
    let source = common::upstream_bundle();
    let profile = common::TestProfile::new("upstream-recovery");
    // Keep the supplied bundle intact. Only the private copy lacks a scorer.
    let staged = profile.0.parent().unwrap().join("bundle");
    std::fs::create_dir_all(&staged).unwrap();
    for name in [trimasel_mozc::LAUNCHER_EXE, "mozc_server.exe"] {
        std::fs::copy(source.join(name), staged.join(name)).unwrap();
    }
    let scorer = trimasel_mozc::LOCAL_ZENZ_SCORER;
    let mut cfg =
        common::config_without_model(EngineFlavor::UpstreamMozc, staged.clone(), &profile);
    enable_test_model(&mut cfg);
    cfg.zenz.debounce = Some(Duration::ZERO);
    let mut engine = trimasel_mozc::WindowsMozcBackend::windows(cfg);
    engine.start().unwrap();
    let pid = engine.server_pid().unwrap();
    let session = engine.create_session().unwrap();

    // The first update is Mozc's own selection. After the failed launch
    // the same selection must still be visible and ready to commit.
    type_recovery_reading(&mut engine, session);
    let mut original = engine.poll_async(session).unwrap().expect("live preview");
    assert!(original.async_pending && !original.zenz_applied);
    assert!(original.committed.is_none());
    assert_eq!(original.preedit.text(), "暑い");
    original.async_pending = false;
    assert_eq!(engine.poll_async(session).unwrap(), Some(original));
    assert!(engine.next_async_delay(session).is_none());
    let result = engine.send_key(session, Key::Enter.into()).unwrap();
    assert_eq!(result.committed.as_deref(), Some("暑い"));
    assert!(result.is_idle());
    assert!(engine.next_async_delay(session).is_none());

    std::fs::copy(source.join(scorer), staged.join(scorer)).unwrap();
    assert!(commit_recovery_reading(&mut engine, session));
    assert_eq!(engine.server_pid(), Some(pid));
    profile
        .check_session(pid, engine.endpoint().unwrap())
        .unwrap();
    engine.delete_session(session).unwrap();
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
    profile
        .check_session(
            engine.server_pid().expect("running server"),
            engine.endpoint().expect("active pipe"),
        )
        .unwrap();
    engine.stop();
}

fn comparison_engine(
    flavor: EngineFlavor,
    enabled: bool,
    profile: &common::TestProfile,
    trace: ScorerTrace,
) -> trimasel_mozc::MozcIpcBackend<trimasel_platform::windows::JobObjectSupervisor, ScorerTrace> {
    let dir = if flavor == EngineFlavor::Mozkey {
        common::mozkey_bundle()
    } else {
        common::upstream_bundle()
    };
    let mut cfg = common::config_without_model(flavor, dir, profile);
    if enabled {
        enable_test_model(&mut cfg);
    }
    let mut engine = trimasel_mozc::MozcIpcBackend::new(
        cfg,
        trimasel_platform::windows::JobObjectSupervisor::new(),
        trace,
    );
    engine.start().unwrap();
    if enabled && flavor == EngineFlavor::Mozkey {
        // Exclude initial model loading from the baseline, as in the V3 test.
        let start = std::time::Instant::now();
        while zenz_commit(&mut engine, "淹れたてのお茶が", "atsui").0 != "熱い" {
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "baseline warm-up failed"
            );
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    engine
}

// Use fresh profiles and the same GGUF for each run. Only synthetic test
// inputs belong here. Use the same keystrokes on both engines.
fn compare_cases<'a>(
    flavor: EngineFlavor,
    enabled: bool,
    cases: &[&'a str],
    selection: Selection,
) -> Vec<homophones::Observation<'a>> {
    let profile = common::TestProfile::new("homophones");
    let trace = ScorerTrace::comparison();
    let mut engine = comparison_engine(flavor, enabled, &profile, trace.clone());
    let mut rows = Vec::new();
    let mut applied = false;
    for (index, &line) in cases.iter().enumerate() {
        // A stalled conversion may never reach the result or browse line.
        let label = format!(
            "{flavor:?} Zenz={enabled} {selection:?} case={}/{}",
            index + 1,
            cases.len()
        );
        eprintln!("comparison-start\t{label}");
        let mut case = line.split('\t');
        let romaji = case.next().unwrap();
        let reading = case.next().unwrap();
        let left = case.next().unwrap();
        let s = engine.create_session().unwrap();
        engine.set_context(s, left, "").unwrap();
        // Discard responses to warm-up, the previous commit and session setup.
        trace.take_preview();
        let mut state = type_text(&mut engine, s, romaji);
        if !enabled {
            assert_eq!(state.preedit.text(), reading);
        }
        if !enabled && selection == Selection::Initial {
            state = engine.send_action(s, EngineAction::Convert).unwrap();
        }
        if let Some(update) = engine
            .settle_async(s, Duration::from_secs(10))
            .unwrap_or_else(|e| panic!("waiting before selection: {label}: {e}"))
        {
            state = update;
        }
        assert!(
            engine.next_async_delay(s).is_none(),
            "pending before selection: {label}"
        );
        applied |= state.zenz_applied;
        assert!(state.committed.is_none(), "{line}");
        if enabled && flavor == EngineFlavor::Mozkey {
            let preview = trace.take_preview();
            eprintln!(
                "mozkey-preview\tpending_seen={}\tapplied={}\tlast_code={}\tafter_wait={}",
                preview.saw_pending,
                state.zenz_applied,
                preview.last_code.unwrap_or("none"),
                preview.after_wait(),
            );
        }
        let (position, steps) = if selection == Selection::Initial {
            (None, None)
        } else {
            let preview = state.preedit.text();
            let corrected = state.zenz_applied;
            let mut press_space = |press| {
                trace.take_replies(); // Exclude setup and any earlier keys.
                let state = engine.send_key(s, Key::Space.into()).unwrap();
                assert!(state.consumed && state.committed.is_none(), "{label}");
                let replies = trace.take_replies();
                eprintln!("space-reply\t{label}\tpress={press}\t{replies}");
                let (page, position) = homophones::space_page(&state);
                let rank = homophones::rank(position);
                eprintln!("space-page\t{label}\tpress={press}\tpage={page}\tposition={rank}");
                (state, position)
            };
            let mut position;
            (state, position) = press_space(1);
            let first = state.preedit.text();
            let first_position = position;
            if selection == Selection::TwoSpaces {
                (state, position) = press_space(2);
            }
            assert!(
                engine.next_async_delay(s).is_none(),
                "pending after Space: {label}"
            );
            if selection == Selection::TwoSpaces {
                let position = position.expect("selection after second Space");
                eprintln!(
                    "browse\t{flavor:?}\t{enabled}\t{line}\t{preview}\t{first}\t{}\tposition={position}\tcorrected={corrected}",
                    state.preedit.text(),
                );
            } else {
                let rank = homophones::rank(position);
                eprintln!(
                    "first-space\t{flavor:?}\t{enabled}\t{line}\t{preview}\t{first}\tposition={rank}\tcorrected={corrected}"
                );
            }
            let steps = homophones::SpaceSteps {
                before: preview,
                first,
                first_position,
            };
            (position, Some(steps))
        };
        let result = engine.send_key(s, Key::Enter.into()).unwrap();
        assert!(result.is_idle(), "{line}");
        let committed = result.committed.unwrap();
        assert_eq!(
            committed,
            state.preedit.text(),
            "{flavor:?} Zenz={enabled} {line}"
        );
        let top: Vec<_> = state
            .candidates
            .into_iter()
            .flat_map(|list| list.candidates)
            .take(5)
            .map(|c| c.text)
            .collect();
        eprintln!(
            "{flavor:?}\t{enabled}\t{line}\t{committed}\t{top:?}\t{:?}",
            state.preedit.segments
        );
        rows.push(homophones::Observation {
            case: line,
            committed,
            top,
            position,
            steps,
        });
        engine.delete_session(s).unwrap();
    }
    profile
        .check_session(engine.server_pid().unwrap(), engine.endpoint().unwrap())
        .unwrap();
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
    let cases = homophones::cases(include_str!("data/homophones.tsv"));
    let mut regressions = Vec::new();
    for enabled in [false, true] {
        let old = compare_cases(EngineFlavor::Mozkey, enabled, &cases, Selection::Initial);
        let new = compare_cases(
            EngineFlavor::UpstreamMozc,
            enabled,
            &cases,
            Selection::Initial,
        );
        eprint!(
            "{}",
            homophones::page_report(Selection::Initial, enabled, &old, &new)
        );
        for (index, &case) in cases.iter().enumerate() {
            let expected = case.rsplit('\t').next().unwrap();
            let baseline = &old[index].committed;
            let candidate = &new[index].committed;
            if enabled && homophones::is_control(case) {
                assert_eq!(baseline, expected, "baseline missed control {case:?}");
            }
            if baseline == expected && candidate != expected {
                regressions.push((enabled, case, baseline.clone(), candidate.clone()));
            }
        }
    }
    assert!(regressions.is_empty(), "{regressions:?}");
}

#[test]
#[ignore = "requires both Windows bundles and TRIMASEL_TEST_GGUF"]
fn upstream_candidate_commit_after_one_space() {
    compare_space_commits(Selection::OneSpace);
}

#[test]
#[ignore = "requires both Windows bundles and TRIMASEL_TEST_GGUF"]
fn upstream_candidate_focus_after_two_spaces() {
    compare_space_commits(Selection::TwoSpaces);
}

fn compare_space_commits(selection: Selection) {
    let _guard = common::serial();
    let cases = homophones::cases(include_str!("data/homophones.tsv"));
    for enabled in [false, true] {
        let old = compare_cases(EngineFlavor::Mozkey, enabled, &cases, selection);
        let new = compare_cases(EngineFlavor::UpstreamMozc, enabled, &cases, selection);
        eprint!(
            "{}",
            homophones::page_report(selection, enabled, &old, &new)
        );
        eprint!(
            "{}",
            homophones::space_report(selection, enabled, &old, &new)
        );
        eprint!(
            "{}",
            homophones::step_report(selection, enabled, &old, &new)
        );
    }
}

fn scorer_reply(pending: bool, code: &str) -> Output {
    Output {
        zenz_live_correction_pending: Some(pending),
        zenz_live_correction_debug: Some(code.to_owned()),
        ..Default::default()
    }
}

#[test]
fn mozkey_preview_keeps_the_last_known_reason_until_the_case_ends() {
    let trace = ScorerTrace::comparison();
    let transport = trace.clone();
    transport.record(&scorer_reply(false, "pipe_open_failed"));
    assert!(trace.pipe_open_error.load(Ordering::Relaxed));
    trace.take_preview(); // Discard the warm-up failure.
    assert_eq!(trace.take_preview(), MozkeyPreview::default());

    transport.record(&scorer_reply(true, "server_loading"));
    transport.record(&scorer_reply(false, "zenz_async_timeout"));
    transport.record(&Output::default());
    let preview = trace.take_preview();
    assert!(preview.saw_pending);
    assert!(!trace.pending.load(Ordering::Relaxed));
    assert_eq!(preview.last_code, Some("zenz_async_timeout"));
    assert_eq!(trace.take_preview(), MozkeyPreview::default());
}

#[test]
fn mozkey_preview_omits_free_form_diagnostics_and_keeps_status_codes_distinct() {
    let trace = ScorerTrace::comparison();
    for message in ["unknown", "same_as_mozc\t文脈", "pipe_open_failed\n"] {
        trace.record(&scorer_reply(false, message));
        assert_eq!(trace.take_preview(), MozkeyPreview::default());
    }
    trace.record(&scorer_reply(false, "same_as_mozc"));
    let preview = trace.take_preview();
    assert!(!preview.saw_pending);
    assert_eq!(preview.last_code, Some("same_as_mozc"));
    assert!(!trace.pipe_open_error.load(Ordering::Relaxed));
}

#[test]
fn mozkey_preview_separates_the_reply_after_waiting_from_an_earlier_code() {
    let trace = ScorerTrace::comparison();
    trace.record(&scorer_reply(true, "server_loading"));
    trace.record(&scorer_reply(false, "same_as_mozc\tprivate context"));
    trace.record(&Output::default());
    let preview = trace.take_preview();
    assert!(preview.saw_pending);
    assert_eq!(preview.last_code, Some("server_loading"));
    assert_eq!(preview.after_wait(), "unrecognized");
    assert!(!format!("{preview:?}").contains("private context"));
    assert_eq!(trace.take_preview().after_wait(), "not_seen");

    for reply in [Output::default(), scorer_reply(false, "")] {
        trace.record(&scorer_reply(true, ""));
        trace.record(&reply);
        let preview = trace.take_preview();
        assert_eq!(preview.after_wait(), "no_code");
        assert_eq!(preview.last_code, None);
    }
}

#[test]
fn mozkey_preview_describes_only_the_last_wait_before_selection() {
    let trace = ScorerTrace::comparison();
    trace.record(&scorer_reply(false, "same_as_mozc"));
    assert_eq!(trace.take_preview().after_wait(), "not_seen");

    trace.record(&scorer_reply(true, ""));
    trace.record(&scorer_reply(false, "zenz_async_timeout"));
    trace.record(&scorer_reply(true, ""));
    assert_eq!(trace.take_preview().after_wait(), "pending");

    trace.record(&scorer_reply(true, ""));
    trace.record(&scorer_reply(false, "same_as_mozc"));
    trace.record(&scorer_reply(true, ""));
    trace.record(&scorer_reply(false, "zenz_async_timeout"));
    trace.record(&scorer_reply(false, "pipe_open_failed"));
    let preview = trace.take_preview();
    assert_eq!(preview.after_wait(), "zenz_async_timeout");
    assert_eq!(preview.last_code, Some("pipe_open_failed"));
}

#[test]
fn recognize_only_the_exact_local_response_timeout_code() {
    let trace = ScorerTrace::comparison();
    let code = "winhttp_receive_response_failed_12002";
    trace.record(&scorer_reply(true, "server_loading"));
    trace.record(&scorer_reply(false, code));
    let preview = trace.take_preview();
    assert_eq!(preview.after_wait(), code);
    assert_eq!(preview.last_code, Some(code));

    for message in [
        format!("{code}0"),
        format!("{code}\tprivate"),
        format!(" {code}"),
    ] {
        trace.record(&scorer_reply(true, ""));
        trace.record(&scorer_reply(false, &message));
        let preview = trace.take_preview();
        assert_eq!(preview.after_wait(), "unrecognized");
        assert_eq!(preview.last_code, None);
    }
}
