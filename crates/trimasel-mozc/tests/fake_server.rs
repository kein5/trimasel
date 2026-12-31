//! Protocol-level tests of `MozcIpcBackend` against an in-process fake
//! server (no conversion bundle needed; runs on every platform).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use prost::Message;
use trimasel_conversion::{
    CandidateId, ConversionEngine, EngineAction, EngineError, EngineFlavor, EngineHealth,
    ZenzSettings,
};
use trimasel_mozc::proto::mozc::commands::{
    self, Input, Output, input::CommandType, output, session_command::CommandType as Command,
};
use trimasel_mozc::proto::mozc::config::Config;
use trimasel_mozc::proto::mozc::ipc::IpcPathInfo;
use trimasel_mozc::{IPC_PROTOCOL_VERSION, MozcBackendConfig, MozcIpcBackend};
use trimasel_platform::{
    IpcTransport, LaunchSpec, Launched, ProcessSupervisor, SupervisorError, TransportError,
};

const SERVER_PID: u32 = 4242;

#[derive(Debug, Default)]
struct FakeSupervisor {
    members: Arc<Mutex<Vec<u32>>>,
    deny_profile: bool,
    deny_helper: bool,
}

impl ProcessSupervisor for FakeSupervisor {
    fn prepare_profile(&self, path: &std::path::Path) -> std::io::Result<()> {
        // No child process or sandbox in these wire tests. Require the
        // fixture created by profile_dir instead of changing its ACL.
        if self.deny_profile {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        std::fs::metadata(path.join("session.ipc")).map(|_| ())
    }

    fn launch(&mut self, _: &LaunchSpec) -> Result<Launched, SupervisorError> {
        assert!(!self.deny_profile, "launch after profile setup failed");
        *self.members.lock().unwrap() = vec![SERVER_PID];
        Ok(Launched {
            main_pid: SERVER_PID,
        })
    }
    fn spawn_helper(
        &self,
        mut command: std::process::Command,
    ) -> std::io::Result<std::process::Child> {
        if self.deny_helper {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        command.spawn()
    }
    fn main_pid(&self) -> Option<u32> {
        self.is_main_alive().then_some(SERVER_PID)
    }
    fn is_main_alive(&self) -> bool {
        self.members.lock().unwrap().contains(&SERVER_PID)
    }
    fn member_pids(&self) -> Vec<u32> {
        self.members.lock().unwrap().clone()
    }
    fn shutdown(&mut self) {
        self.members.lock().unwrap().clear();
    }
}

/// Record decoded requests and use healthy defaults after scripted replies run out.
#[derive(Clone, Debug, Default)]
struct FakeTransport {
    received: Arc<Mutex<Vec<Input>>>,
    ping_timeout: Arc<Mutex<Option<Duration>>>,
    replies: Arc<Mutex<VecDeque<Reply>>>,
}

type Reply = Result<Vec<u8>, TransportError>;

impl FakeTransport {
    fn reply(&self, output: Output) {
        self.replies
            .lock()
            .unwrap()
            .push_back(Ok(output.encode_to_vec()));
    }

    fn take(&self) -> Vec<Input> {
        std::mem::take(&mut *self.received.lock().unwrap())
    }
}

impl IpcTransport for FakeTransport {
    fn round_trip(
        &self,
        _endpoint: &str,
        request: &[u8],
        expected_server_pid: Option<u32>,
        timeout: Duration,
    ) -> Result<Vec<u8>, TransportError> {
        assert_eq!(expected_server_pid, Some(SERVER_PID));
        let input = Input::decode(request).expect("valid request");
        let kind = input.r#type();
        if kind == CommandType::NoOperation {
            *self.ping_timeout.lock().unwrap() = Some(timeout);
        }
        self.received.lock().unwrap().push(input);
        if let Some(reply) = self.replies.lock().unwrap().pop_front() {
            return reply;
        }
        let mut out = Output::default();
        if kind == CommandType::GetConfig {
            out.config = Some(Config::default());
        }
        Ok(out.encode_to_vec())
    }
}

fn profile_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("fake-server-{name}-{}", std::process::id()))
        .join("profile")
        .join("mozc");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let info = IpcPathInfo {
        protocol_version: Some(IPC_PROTOCOL_VERSION),
        key: Some("fake".into()),
        process_id: Some(SERVER_PID),
        ..IpcPathInfo::default()
    }
    .encode_to_vec();
    // Windows and Unix builds of Mozc use different file names.
    std::fs::write(dir.join("session.ipc"), &info).unwrap();
    std::fs::write(dir.join(".session.ipc"), &info).unwrap();
    dir
}

#[test]
fn clear_user_history_clears_both_mozc_stores() {
    let profile = profile_dir("clear");
    let transport = FakeTransport::default();
    let config =
        MozcBackendConfig::new(EngineFlavor::UpstreamMozc, PathBuf::from("bundle"), profile);
    let mut engine = MozcIpcBackend::new(config, FakeSupervisor::default(), transport.clone());
    engine.start().expect("start against the fake server");
    transport.take();

    engine.clear_user_history().expect("clear");
    assert_eq!(
        transport
            .take()
            .iter()
            .map(Input::r#type)
            .collect::<Vec<_>>(),
        vec![
            CommandType::ClearUserHistory,
            CommandType::ClearUserPrediction
        ]
    );
    engine.stop();
}

#[test]
fn rejected_history_clear_still_requests_prediction_clear() {
    let (mut engine, transport, _) = session("clear-rejected");
    transport.take();
    transport.reply(Output {
        error_code: Some(output::ErrorCode::SessionFailure as i32),
        ..Output::default()
    });
    assert!(matches!(
        engine.clear_user_history(),
        Err(EngineError::Rejected(_))
    ));
    let requests = transport.take();
    assert_eq!(
        requests.iter().map(Input::r#type).collect::<Vec<_>>(),
        [
            CommandType::ClearUserHistory,
            CommandType::ClearUserPrediction
        ]
    );

    transport
        .replies
        .lock()
        .unwrap()
        .push_back(Err(TransportError::Timeout));
    assert!(matches!(
        engine.clear_user_history(),
        Err(EngineError::Timeout)
    ));
    assert_eq!(transport.take().len(), 1);
}

#[test]
fn prediction_timeout_after_rejected_history_clear_reaches_the_caller() {
    let (mut engine, transport, _) = session("clear-prediction-timeout");
    transport.take();
    transport.reply(Output {
        error_code: Some(output::ErrorCode::SessionFailure as i32),
        ..Output::default()
    });
    transport
        .replies
        .lock()
        .unwrap()
        .push_back(Err(TransportError::Timeout));
    assert!(matches!(
        engine.clear_user_history(),
        Err(EngineError::Timeout)
    ));
    assert!(matches!(engine.health(), EngineHealth::Degraded { .. }));
}

#[test]
fn clear_user_history_needs_a_running_server() {
    let profile = profile_dir("stopped");
    let config =
        MozcBackendConfig::new(EngineFlavor::UpstreamMozc, PathBuf::from("bundle"), profile);
    let mut engine =
        MozcIpcBackend::new(config, FakeSupervisor::default(), FakeTransport::default());
    assert!(matches!(
        engine.clear_user_history(),
        Err(EngineError::Unavailable(_))
    ));
    assert_eq!(engine.health(), EngineHealth::Stopped);
}

type Backend = MozcIpcBackend<FakeSupervisor, FakeTransport>;

fn backend(name: &str) -> (Backend, FakeTransport) {
    let mut config =
        MozcBackendConfig::new(EngineFlavor::Mozkey, "bundle".into(), profile_dir(name));
    config.startup_timeout = Duration::ZERO;
    let transport = FakeTransport::default();
    (
        MozcIpcBackend::new(config, FakeSupervisor::default(), transport.clone()),
        transport,
    )
}

fn session(name: &str) -> (Backend, FakeTransport, trimasel_conversion::SessionHandle) {
    let (mut engine, transport) = backend(name);
    engine.start().unwrap();
    transport.take();
    transport.reply(Output {
        id: Some(91),
        ..Output::default()
    });
    let handle = engine.create_session().unwrap();
    (engine, transport, handle)
}

#[test]
fn session_uses_server_id_and_starts_in_hiragana() {
    let (_, transport, _) = session("hiragana");
    let inputs = transport.take();
    assert_eq!(inputs.len(), 2);
    assert_eq!(inputs[0].r#type(), CommandType::CreateSession);
    assert_eq!(inputs[1].r#type(), CommandType::SendCommand);
    assert_eq!(inputs[1].id, Some(91));
    let on = inputs[1].command.as_ref().unwrap();
    assert_eq!(on.r#type(), Command::TurnOnIme);
    assert_eq!(
        on.composition_mode,
        Some(commands::CompositionMode::Hiragana as i32)
    );
}

#[test]
fn duplicate_live_server_id_does_not_reconfigure_the_original_session() {
    let (mut engine, transport, original) = session("duplicate-id");
    transport.take();
    engine.set_context(original, "前", "後").unwrap();
    transport.reply(Output {
        id: Some(91),
        ..Output::default()
    });

    assert!(matches!(
        engine.create_session(),
        Err(EngineError::Protocol(_))
    ));
    let requests = transport.take();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].r#type(), CommandType::CreateSession);

    engine.send_key(original, 'a'.into()).unwrap();
    let requests = transport.take();
    assert_eq!(requests[0].id, Some(91));
    let context = requests[0].context.as_ref().unwrap();
    assert_eq!(context.preceding_text.as_deref(), Some("前"));
    assert_eq!(context.following_text.as_deref(), Some("後"));
}

#[test]
fn context_is_isolated_and_empty_text_removes_it() {
    let (mut engine, transport, a) = session("context");
    transport.reply(Output {
        id: Some(92),
        ..Output::default()
    });
    let b = engine.create_session().unwrap();
    transport.take();
    engine.set_context(a, "前文", "後文").unwrap();
    engine.send_key(a, 'a'.into()).unwrap();
    engine.send_key(b, 'b'.into()).unwrap();
    engine.set_context(a, "", "続き").unwrap();
    engine.send_action(a, EngineAction::Submit).unwrap();
    engine.set_context(a, "", "").unwrap();
    engine.send_key(a, 'c'.into()).unwrap();
    let inputs = transport.take();
    let first = inputs[0].context.as_ref().unwrap();
    assert_eq!(first.preceding_text.as_deref(), Some("前文"));
    assert_eq!(first.following_text.as_deref(), Some("後文"));
    assert_eq!(inputs[1].id, Some(92));
    assert!(inputs[1].context.is_none());
    let changed = inputs[2].context.as_ref().unwrap();
    assert!(changed.preceding_text.is_none());
    assert_eq!(changed.following_text.as_deref(), Some("続き"));
    assert!(inputs[3].context.is_none());
}

#[test]
fn selecting_a_candidate_preserves_its_id_and_returns_the_commit() {
    let (mut engine, transport, s) = session("select");
    transport.take();
    let id = CandidateId(-3);
    engine
        .send_action(s, EngineAction::HighlightCandidate(id))
        .unwrap();
    transport.reply(committed("変換🦀"));
    let state = engine
        .send_action(s, EngineAction::SelectCandidate(id))
        .unwrap();
    assert!(state.consumed);
    assert_eq!(state.committed.as_deref(), Some("変換🦀"));
    let inputs = transport.take();
    assert_eq!(inputs.len(), 2);
    for (input, kind) in inputs
        .iter()
        .zip([Command::HighlightCandidate, Command::SelectCandidate])
    {
        let command = input.command.as_ref().unwrap();
        assert_eq!(command.r#type(), kind);
        assert_eq!(command.id, Some(-3));
    }
}

fn callback(delay: u32) -> Output {
    Output {
        callback: Some(output::Callback {
            session_command: Some(commands::SessionCommand {
                r#type: Command::ApplyLiveConversion as i32,
                ..Default::default()
            }),
            delay_millisec: Some(delay),
        }),
        ..Default::default()
    }
}

#[test]
fn a_callback_without_a_command_does_not_signal_pending_work() {
    let (mut engine, transport, s) = session("empty-callback");
    transport.reply(Output {
        callback: Some(output::Callback::default()),
        ..Default::default()
    });
    assert!(!engine.send_key(s, 'a'.into()).unwrap().async_pending);
    assert!(engine.next_async_delay(s).is_none());
    transport.take();
    assert!(engine.poll_async(s).unwrap().is_none());
    assert!(transport.take().is_empty());

    transport.reply(Output {
        callback: Some(output::Callback::default()),
        zenz_live_correction_pending: Some(true),
        ..Default::default()
    });
    assert!(engine.send_key(s, 'b'.into()).unwrap().async_pending);
}

#[test]
fn immediate_callback_is_sent_only_once() {
    let (mut engine, transport, s) = session("callback");
    transport.reply(callback(0));
    assert!(engine.send_key(s, 'a'.into()).unwrap().async_pending);
    transport.take();
    assert_eq!(engine.next_async_delay(s), Some(Duration::ZERO));
    assert!(engine.poll_async(s).unwrap().is_some());
    assert!(engine.poll_async(s).unwrap().is_none());
    let inputs = transport.take();
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].id, Some(91));
    assert_eq!(
        inputs[0].command.as_ref().unwrap().r#type(),
        Command::ApplyLiveConversion
    );
}

#[test]
fn callbacks_use_the_latest_context_per_session_when_polled_in_reverse() {
    let (mut engine, transport, a) = session("callback-context");
    transport.reply(Output {
        id: Some(92),
        ..Output::default()
    });
    let b = engine.create_session().unwrap();
    engine.set_context(a, "前", "後").unwrap();
    engine.set_context(b, "左", "右").unwrap();
    for s in [a, b] {
        transport.reply(callback(0));
        engine.send_key(s, 'a'.into()).unwrap();
    }
    transport.take();
    engine.set_context(a, "更新後", "").unwrap();

    for (s, id, before, after) in [(b, 92, "左", Some("右")), (a, 91, "更新後", None)] {
        assert!(engine.poll_async(s).unwrap().is_some());
        let inputs = transport.take();
        assert_eq!(inputs.len(), 1);
        assert_eq!(inputs[0].id, Some(id));
        let context = inputs[0].context.as_ref().unwrap();
        assert_eq!(context.preceding_text.as_deref(), Some(before));
        assert_eq!(context.following_text.as_deref(), after);
    }
}

#[test]
fn new_output_cancels_a_deferred_callback() {
    let (mut engine, transport, s) = session("deferred");
    transport.reply(callback(u32::MAX));
    engine.send_key(s, 'a'.into()).unwrap();
    transport.take();
    assert!(engine.settle_async(s, Duration::ZERO).unwrap().is_none());
    assert!(engine.next_async_delay(s).is_some());
    assert!(engine.poll_async(s).unwrap().is_none());
    assert!(transport.take().is_empty());
    engine.send_action(s, EngineAction::Revert).unwrap();
    assert_eq!(engine.next_async_delay(s), None);
}

#[test]
fn retyping_the_same_reading_only_polls_the_new_zenz_generation() {
    let (mut engine, transport, s) = session("zenz-retype");
    let correction = |generation| commands::SessionCommand {
        r#type: Command::ApplyZenzLiveCorrection as i32,
        live_conversion_generation: Some(generation),
        live_conversion_key: Some("あ".into()),
        ..Default::default()
    };
    let pending = |generation| Output {
        callback: Some(output::Callback {
            session_command: Some(correction(generation)),
            delay_millisec: Some(0),
        }),
        zenz_live_correction_pending: Some(true),
        ..Default::default()
    };

    // Start the first correction. Its follow-up poll is already due at revert.
    transport.reply(pending(7));
    engine.send_key(s, 'a'.into()).unwrap();
    transport.take();
    transport.reply(pending(7));
    assert!(engine.poll_async(s).unwrap().unwrap().async_pending);
    let start = transport.take();
    assert_eq!(start.len(), 1);
    assert_eq!(start[0].command, Some(correction(7)));
    assert_eq!(engine.next_async_delay(s), Some(Duration::ZERO));

    assert!(
        !engine
            .send_action(s, EngineAction::Revert)
            .unwrap()
            .async_pending
    );
    assert!(engine.poll_async(s).unwrap().is_none());
    let revert = transport.take();
    assert_eq!(revert.len(), 1);
    assert_eq!(
        revert[0].command.as_ref().unwrap().r#type(),
        Command::Revert
    );

    transport.reply(pending(9));
    assert!(engine.send_key(s, 'a'.into()).unwrap().async_pending);
    assert!(!engine.poll_async(s).unwrap().unwrap().async_pending);
    assert!(engine.poll_async(s).unwrap().is_none());
    let requests = transport.take();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].r#type(), CommandType::SendKey);
    assert_eq!(requests[1].r#type(), CommandType::SendCommand);
    assert_eq!(requests[1].id, Some(91));
    assert_eq!(requests[1].command, Some(correction(9)));
}

#[test]
fn rejected_ime_setup_releases_the_server_session() {
    let (mut engine, transport) = backend("rejected-ime");
    engine.start().unwrap();
    transport.take();
    transport.reply(Output {
        id: Some(91),
        ..Default::default()
    });
    transport.reply(Output {
        error_code: Some(output::ErrorCode::SessionFailure as i32),
        ..Default::default()
    });
    transport.replies.lock().unwrap().push_back(Ok(vec![0xff]));

    assert!(matches!(
        engine.create_session(),
        Err(EngineError::Rejected(_))
    ));
    let requests = transport.take();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[2].r#type(), CommandType::DeleteSession);
    assert_eq!(requests[2].id, Some(91));
}

#[test]
fn timed_out_ime_setup_does_not_wait_for_another_request() {
    let (mut engine, transport) = backend("ime-timeout");
    engine.start().unwrap();
    transport.take();
    transport.reply(Output {
        id: Some(92),
        ..Default::default()
    });
    transport
        .replies
        .lock()
        .unwrap()
        .push_back(Err(TransportError::Timeout));
    assert!(matches!(engine.create_session(), Err(EngineError::Timeout)));
    assert_eq!(transport.take().len(), 2);
}

#[test]
fn deleted_and_stopped_sessions_cannot_reach_the_server() {
    let (mut engine, transport, s) = session("stop");
    transport.take();
    engine.set_context(s, "前文", "後文").unwrap();
    engine.delete_session(s).unwrap();
    let requests = transport.take();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].context.is_none());
    assert!(matches!(
        engine.delete_session(s),
        Err(EngineError::UnknownSession(h)) if h == s
    ));
    assert_eq!(requests[0].r#type(), CommandType::DeleteSession);
    assert_eq!(requests[0].id, Some(91));
    assert!(
        matches!(engine.send_key(s, 'x'.into()), Err(EngineError::UnknownSession(h)) if h == s)
    );
    assert!(transport.take().is_empty());
    transport.reply(Output {
        id: Some(91),
        ..Default::default()
    });
    let next = engine.create_session().unwrap();
    assert_ne!(s, next);
    engine.stop();
    assert_eq!(engine.health(), EngineHealth::Stopped);
    assert!(engine.supervised_pids().is_empty());
    assert!(engine.endpoint().is_none());
    assert!(matches!(
        engine.poll_async(next),
        Err(EngineError::UnknownSession(_))
    ));
}

fn session_failure() -> Output {
    Output {
        error_code: Some(output::ErrorCode::SessionFailure as i32),
        ..Default::default()
    }
}

fn composing(text: &str) -> Output {
    Output {
        consumed: Some(true),
        preedit: Some(commands::Preedit {
            segment: vec![commands::preedit::Segment {
                value: text.into(),
                value_length: 1,
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Types and session ids of the requests since the last call.
fn sent(transport: &FakeTransport) -> Vec<(CommandType, Option<u64>)> {
    let requests = transport.take();
    requests.iter().map(|i| (i.r#type(), i.id)).collect()
}

#[test]
fn a_key_reaches_a_new_session_when_the_server_dropped_the_unused_one() {
    let (mut engine, transport, s) = session("expired");
    engine.set_context(s, "前文", "").unwrap();
    // A word was composed and committed; then nothing for an hour.
    transport.reply(composing("あ"));
    engine.send_key(s, 'a'.into()).unwrap();
    transport.reply(committed("あ"));
    engine.send_action(s, EngineAction::Submit).unwrap();
    transport.take();

    transport.reply(session_failure());
    transport.reply(Output {
        id: Some(92),
        ..Default::default()
    });
    transport.reply(Output::default());
    transport.reply(composing("n"));
    let state = engine.send_key(s, 'n'.into()).unwrap();
    assert_eq!(state.preedit.text(), "n");
    let requests = transport.take();
    let kinds: Vec<_> = requests.iter().map(|i| (i.r#type(), i.id)).collect();
    assert_eq!(
        kinds,
        [
            (CommandType::SendKey, Some(91)),
            (CommandType::CreateSession, None),
            (CommandType::SendCommand, Some(92)),
            (CommandType::SendKey, Some(92)),
        ]
    );
    let on = requests[2].command.as_ref().unwrap();
    assert_eq!(on.r#type(), Command::TurnOnIme);
    assert_eq!(requests[3].key, requests[0].key);
    assert_eq!(requests[3].context, requests[0].context);
    let context = requests[3].context.as_ref().unwrap();
    assert_eq!(context.preceding_text.as_deref(), Some("前文"));

    // The new session stays; the old one is not used or released again.
    engine.send_key(s, 'i'.into()).unwrap();
    engine.delete_session(s).unwrap();
    assert_eq!(
        sent(&transport),
        [
            (CommandType::SendKey, Some(92)),
            (CommandType::DeleteSession, Some(92)),
        ]
    );
}

#[test]
fn expired_session_cannot_retry_a_key_into_another_live_session() {
    let (mut engine, transport, expired) = session("replacement-collision");
    transport.reply(Output {
        id: Some(92),
        ..Output::default()
    });
    let active = engine.create_session().unwrap();
    engine.set_context(expired, "前", "後").unwrap();
    engine.set_context(active, "左", "右").unwrap();
    transport.take();

    transport.reply(session_failure());
    transport.reply(Output {
        id: Some(92),
        ..Output::default()
    });
    assert!(matches!(
        engine.send_key(expired, 'a'.into()),
        Err(EngineError::Protocol(_))
    ));
    assert_eq!(
        sent(&transport),
        [
            (CommandType::SendKey, Some(91)),
            (CommandType::CreateSession, None),
        ]
    );

    engine.delete_session(expired).unwrap();
    engine.send_key(active, 'k'.into()).unwrap();
    let requests = transport.take();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].r#type(), CommandType::DeleteSession);
    assert_eq!(requests[0].id, Some(91));
    assert_eq!(requests[1].r#type(), CommandType::SendKey);
    assert_eq!(requests[1].id, Some(92));
    let context = requests[1].context.as_ref().unwrap();
    assert_eq!(context.preceding_text.as_deref(), Some("左"));
    assert_eq!(context.following_text.as_deref(), Some("右"));
}

#[test]
fn a_dropped_composition_is_reported_and_can_be_cleared() {
    let (mut engine, transport, s) = session("expired-composition");
    transport.reply(composing("に"));
    engine.send_key(s, 'n'.into()).unwrap();
    transport.take();

    // The server no longer has the word: typing on would lose its start, and
    // committing would lose all of it. That holds until it is discarded.
    for _ in 0..2 {
        transport.reply(session_failure());
        assert!(matches!(
            engine.send_key(s, 'h'.into()),
            Err(EngineError::Rejected(_))
        ));
        assert_eq!(sent(&transport), [(CommandType::SendKey, Some(91))]);
        for action in [
            EngineAction::Submit,
            EngineAction::SelectCandidate(CandidateId(1)),
        ] {
            transport.reply(session_failure());
            assert!(matches!(
                engine.send_action(s, action),
                Err(EngineError::Rejected(_))
            ));
            assert_eq!(sent(&transport), [(CommandType::SendCommand, Some(91))]);
        }
    }

    let mut old = 91;
    for discard in [EngineAction::Revert, EngineAction::ResetContext] {
        transport.reply(session_failure());
        transport.reply(Output {
            id: Some(old + 1),
            ..Default::default()
        });
        assert!(engine.send_action(s, discard).unwrap().is_idle());
        assert_eq!(
            sent(&transport),
            [
                (CommandType::SendCommand, Some(old)),
                (CommandType::CreateSession, None),
                (CommandType::SendCommand, Some(old + 1)),
                (CommandType::SendCommand, Some(old + 1)),
            ]
        );
        old += 1;
        transport.reply(composing("あ"));
        engine.send_key(s, 'a'.into()).unwrap();
        assert_eq!(sent(&transport), [(CommandType::SendKey, Some(old))]);
    }
}

#[test]
fn a_server_that_refuses_every_session_gets_one_retry() {
    let (mut engine, transport, s) = session("refused");
    transport.take();
    // The new session is refused, too.
    transport.reply(session_failure());
    transport.reply(session_failure());
    assert!(matches!(
        engine.send_key(s, 'a'.into()),
        Err(EngineError::Rejected(_))
    ));
    assert_eq!(transport.take().len(), 2);

    // The new session cannot be used either.
    transport.reply(session_failure());
    transport.reply(Output {
        id: Some(92),
        ..Default::default()
    });
    transport.reply(Output::default());
    transport.reply(session_failure());
    assert!(matches!(
        engine.send_key(s, 'a'.into()),
        Err(EngineError::Rejected(_))
    ));
    assert_eq!(transport.take().len(), 4);
}

#[test]
fn a_server_that_fails_during_the_replacement_is_reported_as_down() {
    // Creating the session, switching it on, and the key sent again.
    for step in 0..3 {
        for error in [TransportError::Timeout, TransportError::NotFound] {
            let (mut engine, transport, s) = session("down-during-replacement");
            transport.reply(session_failure());
            for _ in 0..step {
                transport.reply(Output {
                    id: Some(92),
                    ..Default::default()
                });
            }
            transport.replies.lock().unwrap().push_back(Err(error));
            let result = engine.send_key(s, 'a'.into());
            // The caller restarts the server and types the key directly.
            assert!(result.unwrap_err().is_backend_failure(), "step {step}");
        }
    }
}

#[test]
fn an_unknown_error_code_is_not_a_successful_key_response() {
    let (mut engine, transport, s) = session("unknown-error-code");
    transport.reply(Output {
        error_code: Some(999),
        ..Default::default()
    });
    assert!(matches!(
        engine.send_key(s, 'a'.into()),
        Err(EngineError::Protocol(_))
    ));
    assert_eq!(engine.health(), EngineHealth::Ready);

    transport.reply(Output {
        error_code: Some(output::ErrorCode::SessionSuccess as i32),
        ..Default::default()
    });
    engine.send_key(s, 'b'.into()).unwrap();
}

#[test]
fn a_bad_reply_is_distinct_from_a_server_timeout() {
    let (mut engine, transport, s) = session("errors");
    transport.replies.lock().unwrap().push_back(Ok(vec![0xff]));
    assert!(matches!(
        engine.send_key(s, 'a'.into()),
        Err(EngineError::Protocol(_))
    ));
    // The new session that would replace this one is refused, too.
    transport.reply(session_failure());
    transport.reply(session_failure());
    assert!(matches!(
        engine.send_key(s, 'b'.into()),
        Err(EngineError::Rejected(_))
    ));
    assert_eq!(engine.health(), EngineHealth::Ready);
    transport
        .replies
        .lock()
        .unwrap()
        .push_back(Err(TransportError::Timeout));
    assert!(matches!(
        engine.send_key(s, 'c'.into()),
        Err(EngineError::Timeout)
    ));
    assert!(matches!(engine.health(), EngineHealth::Degraded { .. }));
}

#[test]
fn startup_ping_respects_the_endpoint_timeout() {
    for limit in [Duration::MAX, Duration::ZERO, Duration::from_millis(50)] {
        let mut config = MozcBackendConfig::new(
            EngineFlavor::Mozkey,
            "bundle".into(),
            profile_dir("ping-timeout"),
        );
        config.startup_timeout = limit;
        let transport = FakeTransport::default();
        let mut engine = MozcIpcBackend::new(config, FakeSupervisor::default(), transport.clone());
        engine.start().unwrap();
        let timeout = transport.ping_timeout.lock().unwrap().unwrap();
        if limit == Duration::MAX {
            assert_eq!(timeout, Duration::from_millis(500));
        } else {
            assert!(timeout <= limit);
        }
        assert_eq!(engine.health(), EngineHealth::Ready);
    }
}

#[test]
fn server_exit_leaves_helpers_for_stop_or_drop_to_reap() {
    for explicit_stop in [true, false] {
        let supervisor = FakeSupervisor::default();
        let members = supervisor.members.clone();
        let config = MozcBackendConfig::new(
            EngineFlavor::Mozkey,
            "bundle".into(),
            profile_dir(if explicit_stop {
                "stop-helpers"
            } else {
                "drop-helpers"
            }),
        );
        let mut engine = MozcIpcBackend::new(config, supervisor, FakeTransport::default());
        engine.start().unwrap();
        // The server exits while its scorer and llama-server are still alive.
        *members.lock().unwrap() = vec![4243, 4244];
        assert!(matches!(engine.health(), EngineHealth::Degraded { .. }));
        assert_eq!(engine.supervised_pids(), [4243, 4244]);
        if explicit_stop {
            engine.stop();
            assert!(engine.supervised_pids().is_empty());
            assert!(engine.endpoint().is_none());
            assert_eq!(engine.health(), EngineHealth::Stopped);
        }
        drop(engine);
        assert!(members.lock().unwrap().is_empty());
    }
}

#[test]
fn zero_startup_timeout_stops_after_one_failed_ping() {
    let (mut engine, transport) = backend("ping-once");
    transport
        .replies
        .lock()
        .unwrap()
        .push_back(Err(TransportError::NotFound));
    assert!(matches!(engine.start(), Err(EngineError::Timeout)));
    assert_eq!(transport.take().len(), 1);
    assert!(engine.supervised_pids().is_empty());
}

#[test]
fn startup_failure_releases_the_process_and_allows_retry() {
    let (mut engine, transport) = backend("retry");
    transport.reply(Output::default()); // ping
    transport.reply(Output::default()); // missing config
    assert!(matches!(engine.start(), Err(EngineError::Protocol(_))));
    assert!(engine.supervised_pids().is_empty());
    assert_eq!(engine.server_pid(), None);
    assert!(matches!(engine.health(), EngineHealth::Degraded { .. }));
    let failure = engine.health();
    assert!(matches!(
        engine.create_session(),
        Err(EngineError::Unavailable(_))
    ));
    assert_eq!(engine.health(), failure);
    engine.start().unwrap();
    assert_eq!(engine.server_pid(), Some(SERVER_PID));
    assert_eq!(engine.health(), EngineHealth::Ready);
    transport.take();
    engine.start().unwrap();
    assert!(transport.take().is_empty());
}

#[test]
fn mozkey_enables_live_conversion_without_enabling_feedback() {
    let (mut engine, transport) = backend("zenz");
    engine.start().unwrap();
    transport.take();
    engine
        .zenz()
        .unwrap()
        .apply_zenz_settings(&ZenzSettings {
            enabled: true,
            feedback_learning: false,
            debounce: Some(Duration::MAX),
            ..Default::default()
        })
        .unwrap();
    let inputs = transport.take();
    assert_eq!(inputs[0].r#type(), CommandType::GetConfig);
    assert_eq!(inputs[1].r#type(), CommandType::SetConfig);
    let config = inputs[1].config.as_ref().unwrap();
    assert_eq!(config.use_live_conversion, Some(true));
    assert_eq!(config.use_zenz_live_correction, Some(true));
    assert_eq!(config.zenz_live_correction_delay_msec, Some(u32::MAX));
    assert_eq!(config.use_auto_conversion, Some(false));
    assert_eq!(config.enable_english_input_exceptions, Some(false));
    assert_eq!(config.auto_update_english_presets, Some(false));
    assert_eq!(config.enable_external_dictionary, Some(false));
    assert_eq!(config.use_zenz_feedback_learning, Some(false));
    assert_eq!(config.use_zenz_feedback_recording, Some(false));
    assert_eq!(config.use_zenz_feedback_reuse, Some(false));
    assert_eq!(config.use_zenz_mozc_history_learning, Some(false));
}

#[test]
fn mozkey_overrides_imported_dictionary_settings_and_scorer_pipe() {
    let (mut engine, transport) = backend("imported-settings");
    transport.reply(Output::default()); // startup ping
    transport.reply(Output {
        config: Some(Config {
            enable_english_input_exceptions: Some(true),
            auto_update_english_presets: Some(true),
            enable_external_dictionary: Some(true),
            zenz_live_correction_pipe_name: Some(r"\\.\pipe\mozc_zenz_scorer".into()),
            ..Config::default()
        }),
        ..Output::default()
    });
    engine.start().unwrap();
    let inputs = transport.take();
    assert_eq!(inputs[2].r#type(), CommandType::SetConfig);
    let config = inputs[2].config.as_ref().unwrap();
    assert_eq!(config.enable_english_input_exceptions, Some(false));
    assert_eq!(config.auto_update_english_presets, Some(false));
    assert_eq!(config.enable_external_dictionary, Some(false));
    assert_eq!(
        config.zenz_live_correction_pipe_name(),
        r"\\.\pipe\trimasel_mozc_zenz_scorer"
    );
}

#[test]
fn startup_ignores_stale_endpoint_records_before_contacting_the_server() {
    let profile = profile_dir("stale-endpoint");
    let mut config = MozcBackendConfig::new(EngineFlavor::Mozkey, "bundle".into(), profile.clone());
    config.startup_timeout = Duration::ZERO;
    let transport = FakeTransport::default();
    let mut engine = MozcIpcBackend::new(config, FakeSupervisor::default(), transport.clone());
    let publish = |process_id, version, key: &str| {
        let record = IpcPathInfo {
            process_id,
            protocol_version: Some(version),
            key: Some(key.into()),
            ..Default::default()
        }
        .encode_to_vec();
        for name in ["session.ipc", ".session.ipc"] {
            std::fs::write(profile.join(name), &record).unwrap();
        }
    };

    for pid in [None, Some(SERVER_PID + 1)] {
        publish(pid, IPC_PROTOCOL_VERSION, "old");
        assert!(matches!(engine.start(), Err(EngineError::Timeout)));
        assert!(transport.take().is_empty());
        assert!(engine.supervised_pids().is_empty());
        assert!(engine.endpoint().is_none());
    }

    publish(Some(SERVER_PID), IPC_PROTOCOL_VERSION + 1, "incompatible");
    assert!(matches!(engine.start(), Err(EngineError::Protocol(_))));
    assert!(transport.take().is_empty());
    assert!(engine.supervised_pids().is_empty());

    publish(Some(SERVER_PID), IPC_PROTOCOL_VERSION, "fresh");
    engine.start().unwrap();
    assert_eq!(
        engine.endpoint(),
        Some(r"\\.\pipe\trimasel.mozc.fresh.session")
    );
    assert_eq!(transport.take()[0].r#type(), CommandType::NoOperation);
}

#[test]
fn a_server_switch_during_typing_keeps_keys_local_until_restart() {
    use trimasel_conversion::{ResilientEngine, RestartPolicy};

    let (primary, transport) = backend("switch-while-typing");
    let mut engine = ResilientEngine::new(Box::new(primary), RestartPolicy { backoff: vec![] });
    engine.start().unwrap();
    let session = engine.create_session().unwrap();
    let prepare = |id, text| {
        transport.reply(Output {
            id: Some(id),
            ..Default::default()
        });
        transport.reply(Output::default()); // Turn on the IME.
        transport.reply(committed(text));
    };
    let type_key = |engine: &mut ResilientEngine, key: char| {
        engine
            .send_key(session, key.into())
            .unwrap()
            .committed
            .unwrap()
    };
    prepare(91, "あ");
    assert_eq!(type_key(&mut engine, 'a'), "あ");
    transport.take();

    // The transport refuses the request before writing to the new owner.
    transport
        .replies
        .lock()
        .unwrap()
        .push_back(Err(TransportError::WrongServer {
            expected: SERVER_PID,
            actual: SERVER_PID + 1,
        }));
    assert_eq!(type_key(&mut engine, 'b'), "b");
    assert!(matches!(engine.health(), EngineHealth::Degraded { .. }));
    let attempts = transport.take();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].r#type(), CommandType::SendKey);
    assert_eq!(type_key(&mut engine, 'c'), "c");
    assert!(transport.take().is_empty());

    engine.restart_now().unwrap();
    prepare(92, "え");
    assert_eq!(type_key(&mut engine, 'e'), "え");
    let keys: Vec<_> = transport
        .take()
        .into_iter()
        .filter(|i| i.r#type() == CommandType::SendKey)
        .collect();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].id, Some(92));
    assert_eq!(keys[0].key.as_ref().unwrap().key_code(), 'e' as u32);
}

#[test]
fn wrong_server_stops_startup_before_config_or_text_is_sent() {
    let (mut engine, transport) = backend("collision");
    transport
        .replies
        .lock()
        .unwrap()
        .push_back(Err(TransportError::WrongServer {
            expected: SERVER_PID,
            actual: SERVER_PID + 1,
        }));
    assert!(matches!(engine.start(), Err(EngineError::Unavailable(_))));
    assert!(engine.supervised_pids().is_empty());
    let inputs = transport.take();
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].r#type(), CommandType::NoOperation);
}

#[test]
fn segment_resize_sends_one_shifted_arrow_per_character() {
    use commands::key_event::{ModifierKey, SpecialKey};
    let (mut engine, transport, s) = session("resize");
    transport.take();
    for (delta, arrow) in [(-2_i32, SpecialKey::Left), (3, SpecialKey::Right)] {
        engine
            .send_action(s, EngineAction::ResizeSegment(delta))
            .unwrap();
        let inputs = transport.take();
        assert_eq!(inputs.len(), delta.unsigned_abs() as usize);
        for input in inputs {
            let key = input.key.unwrap();
            assert_eq!(key.special_key(), arrow);
            assert_eq!(key.modifier_keys, [ModifierKey::Shift as i32]);
        }
    }
}

fn committed(text: &str) -> Output {
    Output {
        consumed: Some(true),
        result: Some(commands::Result {
            r#type: commands::result::ResultType::String as i32,
            value: text.into(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn commit_candidate_prefers_submit_but_keeps_an_early_commit() {
    let (mut engine, transport, s) = session("submit");
    transport.take();
    for (submit, expected) in [(Output::default(), "文"), (committed("文章"), "文章")] {
        transport.reply(committed("文"));
        transport.reply(submit);
        let state = engine.commit_candidate(s, CandidateId(0)).unwrap();
        assert_eq!(state.committed.as_deref(), Some(expected));
        let kinds: Vec<_> = transport
            .take()
            .into_iter()
            .map(|input| input.command.unwrap().r#type())
            .collect();
        assert_eq!(kinds, [Command::SelectCandidate, Command::Submit]);
    }
}

#[test]
fn reset_clears_context_before_the_reset_command_and_next_key() {
    let (mut engine, transport, s) = session("reset");
    transport.take();
    for direct in [false, true] {
        engine.set_context(s, "前", "後").unwrap();
        if direct {
            engine.send_action(s, EngineAction::ResetContext).unwrap();
        } else {
            engine.reset(s).unwrap();
        }
        engine.send_key(s, 'a'.into()).unwrap();
        let inputs = transport.take();
        assert_eq!(inputs.len(), 2);
        assert_eq!(
            inputs[0].command.as_ref().unwrap().r#type(),
            Command::ResetContext
        );
        assert_eq!(inputs[1].r#type(), CommandType::SendKey);
        assert!(inputs.iter().all(|input| input.context.is_none()));
    }
}

#[test]
fn settling_drains_chained_callbacks_and_returns_the_last_state() {
    let (mut engine, transport, s) = session("settle");
    transport.reply(callback(0));
    engine.send_key(s, 'a'.into()).unwrap();
    transport.reply(callback(0));
    transport.reply(committed("あ"));
    let state = engine
        .settle_async(s, Duration::from_secs(10))
        .unwrap()
        .unwrap();
    assert_eq!(state.committed.as_deref(), Some("あ"));
    assert_eq!(engine.next_async_delay(s), None);
}

#[test]
fn startup_reports_the_applied_debounce() {
    let mut config = MozcBackendConfig::new(
        EngineFlavor::Mozkey,
        "bundle".into(),
        profile_dir("zenz-startup-delay"),
    );
    config.zenz.debounce = Some(Duration::from_micros(999));
    let mut engine =
        MozcIpcBackend::new(config, FakeSupervisor::default(), FakeTransport::default());
    engine.start().unwrap();
    assert_eq!(
        engine.zenz().unwrap().zenz_settings().debounce,
        Some(Duration::ZERO)
    );
}

#[test]
fn reported_debounce_matches_the_milliseconds_sent_to_mozkey() {
    let (mut engine, transport) = backend("zenz-debounce");
    engine.start().unwrap();
    transport.take();
    for (requested, expected) in [
        (Duration::from_micros(1_234_567), 1234),
        (Duration::MAX, u32::MAX),
    ] {
        let zenz = engine.zenz().unwrap();
        zenz.apply_zenz_settings(&ZenzSettings {
            debounce: Some(requested),
            ..Default::default()
        })
        .unwrap();
        let sent = transport.take();
        assert_eq!(sent[1].r#type(), CommandType::SetConfig);
        assert_eq!(
            sent[1]
                .config
                .as_ref()
                .unwrap()
                .zenz_live_correction_delay_msec,
            Some(expected)
        );
        assert_eq!(
            zenz.zenz_settings().debounce,
            Some(Duration::from_millis(u64::from(expected)))
        );
    }
}

#[test]
fn rejected_zenz_settings_leave_the_last_accepted_settings_in_effect() {
    let (mut engine, transport) = backend("zenz-rejected");
    engine.start().unwrap();
    let accepted = ZenzSettings {
        debounce: Some(Duration::from_millis(300)),
        ..Default::default()
    };
    engine
        .zenz()
        .unwrap()
        .apply_zenz_settings(&accepted)
        .unwrap();
    assert_eq!(engine.zenz().unwrap().zenz_settings(), accepted);
    transport.take();

    transport.reply(Output {
        config: Some(Config::default()),
        ..Default::default()
    });
    transport.reply(Output {
        error_code: Some(output::ErrorCode::SessionFailure as i32),
        ..Default::default()
    });
    let rejected = ZenzSettings {
        enabled: true,
        feedback_learning: true,
        debounce: None,
        ..Default::default()
    };
    assert!(matches!(
        engine.zenz().unwrap().apply_zenz_settings(&rejected),
        Err(EngineError::Rejected(_))
    ));
    let requests = transport.take();
    assert_eq!(requests[1].r#type(), CommandType::SetConfig);
    assert_eq!(
        requests[1]
            .config
            .as_ref()
            .unwrap()
            .use_zenz_live_correction,
        Some(true)
    );
    assert_eq!(engine.zenz().unwrap().zenz_settings(), accepted);
    assert_eq!(engine.config().zenz, accepted);
}

#[test]
fn zero_resize_sends_no_key_and_still_validates_the_session() {
    let (mut engine, transport, s) = session("resize-zero");
    transport.take();
    let state = engine
        .send_action(s, EngineAction::ResizeSegment(0))
        .unwrap();
    assert!(transport.take().is_empty());
    assert!(!state.consumed);
    assert!(state.committed.is_none());
    engine.delete_session(s).unwrap();
    assert_eq!(
        engine.send_action(s, EngineAction::ResizeSegment(0)),
        Err(EngineError::UnknownSession(s))
    );
}

#[test]
fn conversion_choices_survive_server_restart_and_preserve_unowned_fields() {
    use trimasel_conversion::HistoryMode;
    use trimasel_mozc::proto::mozc::config::config::HistoryLearningLevel;
    let (mut engine, transport) = backend("conversion-preferences");
    engine.start().unwrap();
    transport.take();
    let choices = ZenzSettings {
        live_conversion: true,
        enabled: false,
        feedback_learning: true,
        history: HistoryMode::ReadOnly,
        debounce: Some(Duration::from_millis(900)),
    };
    transport.reply(Output {
        config: Some(Config {
            punctuation_method: Some(1),
            ..Default::default()
        }),
        ..Default::default()
    });
    engine
        .zenz()
        .unwrap()
        .apply_zenz_settings(&choices)
        .unwrap();
    let sent = transport.take();
    assert_eq!(sent[0].r#type(), CommandType::GetConfig);
    let config = sent[1].config.as_ref().unwrap();
    assert_eq!(config.punctuation_method, Some(1));
    assert_eq!(
        config.history_learning_level(),
        HistoryLearningLevel::ReadOnly
    );
    assert_eq!(config.use_live_conversion, Some(true));
    assert_eq!(config.use_zenz_live_correction, Some(false));
    assert_eq!(config.zenz_live_correction_delay_msec, Some(900));
    assert_eq!(config.use_zenz_feedback_learning, Some(true));
    assert_eq!(config.use_zenz_feedback_recording, Some(true));
    assert_eq!(config.use_zenz_feedback_reuse, Some(true));
    assert_eq!(config.use_zenz_mozc_history_learning, Some(true));
    engine.stop();
    engine.start().unwrap();
    let restarted = transport.take();
    let mut expected = config.clone();
    expected.punctuation_method = None;
    assert_eq!(restarted.last().unwrap().config, Some(expected));

    transport.reply(Output {
        config: Some(Config {
            zenz_live_correction_delay_msec: Some(1234),
            ..Default::default()
        }),
        ..Default::default()
    });
    engine
        .zenz()
        .unwrap()
        .apply_zenz_settings(&ZenzSettings {
            history: HistoryMode::Off,
            ..Default::default()
        })
        .unwrap();
    let sent = transport.take();
    let config = sent[1].config.as_ref().unwrap();
    assert_eq!(
        config.history_learning_level(),
        HistoryLearningLevel::NoHistory
    );
    assert_eq!(config.zenz_live_correction_delay_msec, Some(1234));
}

#[test]
fn astarot_message_field_disables_history_and_releases_the_server() {
    use trimasel_conversion::HistoryMode;
    use trimasel_mozc::proto::mozc::config::config::HistoryLearningLevel;

    let profile = profile_dir("astarot");
    let server = profile.parent().unwrap().join("bundle");
    let mut config = MozcBackendConfig::new(EngineFlavor::Mozkey, server, profile);
    config.history_learning = false;
    config.zenz.enabled = false;
    let transport = FakeTransport::default();
    let mut engine = MozcIpcBackend::new(config, FakeSupervisor::default(), transport.clone());
    for _ in 0..2 {
        engine.start().unwrap();
        engine.start().unwrap();
        transport.reply(Output {
            id: Some(77),
            ..Output::default()
        });
        let session = engine.create_session().unwrap();
        engine.send_key(session, 'a'.into()).unwrap();
        let extension = engine.zenz().unwrap();
        extension
            .apply_zenz_settings(&ZenzSettings {
                feedback_learning: true,
                ..ZenzSettings::default()
            })
            .unwrap();
        assert_eq!(extension.zenz_settings().history, HistoryMode::Off);
        engine.delete_session(session).unwrap();
        engine.stop();
        assert_eq!(engine.server_pid(), Option::None);
        let inputs = transport.take();
        use CommandType::*;
        assert_eq!(
            inputs.iter().map(Input::r#type).collect::<Vec<_>>(),
            [
                NoOperation,
                GetConfig,
                SetConfig,
                CreateSession,
                SendCommand,
                SendKey,
                GetConfig,
                SetConfig,
                DeleteSession
            ]
        );
        for i in [2, 7] {
            let c = inputs[i].config.as_ref().unwrap();
            assert_eq!(
                c.history_learning_level,
                Some(HistoryLearningLevel::NoHistory as i32)
            );
            assert_eq!(c.use_live_conversion, Some(false));
            assert_eq!(c.use_zenz_live_correction, Some(false));
            assert_eq!(c.use_zenz_feedback_learning, Some(false));
            assert_eq!(c.use_zenz_feedback_recording, Some(false));
            assert_eq!(c.use_zenz_mozc_history_learning, Some(false));
        }
        assert_eq!(inputs[5].id, Some(77));
        assert_eq!(inputs[8].id, Some(77));
    }
}

#[test]
fn profile_failure_prevents_launch_and_ipc() {
    let config =
        MozcBackendConfig::new(EngineFlavor::Mozkey, "bundle".into(), profile_dir("denied"));
    let supervisor = FakeSupervisor {
        deny_profile: true,
        ..Default::default()
    };
    let transport = FakeTransport::default();
    let mut engine = MozcIpcBackend::new(config, supervisor, transport.clone());
    assert!(matches!(engine.start(), Err(EngineError::Unavailable(_))));
    assert!(transport.take().is_empty());
    assert_eq!(engine.server_pid(), None);
}

#[cfg(unix)]
mod local_ranking {
    use super::*;
    use commands::preedit::{Segment, segment::Annotation};
    use std::os::unix::fs::PermissionsExt;
    use trimasel_conversion::{Key, SessionHandle};

    // A concurrently spawned child can inherit another test's writable
    // script descriptor until exec, causing ETXTBSY on Linux. Serialize
    // only the tests that create and launch these stand-in executables.
    static SCORER_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn converted() -> Output {
        Output {
            consumed: Some(true),
            preedit: Some(commands::Preedit {
                cursor: 2,
                segment: vec![Segment {
                    annotation: Annotation::Highlight as i32,
                    key: Some("あつい".into()),
                    value: "暑い".into(),
                    value_length: 2,
                    ..Default::default()
                }],
                ..Default::default()
            }),
            all_candidate_words: Some(commands::CandidateList {
                candidates: [(11, "暑い"), (31, "熱い"), (74, "厚い")]
                    .into_iter()
                    .map(|(id, text)| commands::CandidateWord {
                        id: Some(id),
                        value: Some(text.into()),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn start(name: &str, response: &str) -> (Backend, FakeTransport, SessionHandle) {
        start_script(name, &format!("printf '%s' '{response}'"))
    }

    fn start_script(name: &str, output: &str) -> (Backend, FakeTransport, SessionHandle) {
        start_with_supervisor(name, output, FakeSupervisor::default())
    }

    fn start_with_supervisor(
        name: &str,
        output: &str,
        supervisor: FakeSupervisor,
    ) -> (Backend, FakeTransport, SessionHandle) {
        let profile = profile_dir(&format!("local-ranking-{name}"));
        let dir = profile.parent().unwrap().to_owned();
        let script = dir.join(trimasel_mozc::LOCAL_ZENZ_SCORER);
        std::fs::write(&script, format!("#!/bin/sh\ncat >/dev/null\n{output}\n")).unwrap();
        std::fs::set_permissions(script, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut config = MozcBackendConfig::new(EngineFlavor::UpstreamMozc, dir, profile);
        config.zenz_model = Some("model".into());
        config.zenz.enabled = true;
        config.zenz.debounce = Some(Duration::ZERO);
        let t = FakeTransport::default();
        let mut e = MozcIpcBackend::new(config, supervisor, t.clone());
        e.start().unwrap();
        t.reply(Output {
            id: Some(19),
            ..Default::default()
        });
        let h = e.create_session().unwrap();
        e.set_context(h, "淹れたてのお茶が", "").unwrap();
        t.take();
        (e, t, h)
    }

    fn prepare(name: &str, response: &str) -> (Backend, FakeTransport, SessionHandle) {
        let (mut e, t, h) = start(name, response);
        t.reply(converted());
        assert!(
            e.send_action(h, EngineAction::Convert)
                .unwrap()
                .async_pending
        );
        t.take();
        (e, t, h)
    }

    fn kana(text: &str) -> Output {
        let mut output = composing(text);
        output.preedit.as_mut().unwrap().cursor = text.chars().count() as u32;
        output
    }

    #[test]
    fn live_ranking_needs_no_extra_space_and_editing_restores_kana() {
        let _guard = SCORER_TEST.lock().unwrap_or_else(|e| e.into_inner());
        use commands::key_event::SpecialKey;
        let (mut e, t, h) = start("live-edit", "熱い");
        t.reply(kana("あつｉ"));
        assert!(!e.send_key(h, 'i'.into()).unwrap().async_pending);
        t.reply(kana("あつい"));
        assert!(e.send_key(h, 'i'.into()).unwrap().async_pending);
        t.take();
        t.reply(converted());
        let mut corrected = converted();
        corrected.preedit.as_mut().unwrap().segment[0].value = "熱い".into();
        t.reply(corrected);
        let preview = e.settle_async(h, Duration::from_secs(3)).unwrap().unwrap();
        assert!(preview.zenz_applied);
        assert_eq!(preview.preedit.text(), "熱い");
        let requests = t.take();
        assert_eq!(requests.len(), 2);
        assert_eq!(
            requests[0].key.as_ref().unwrap().special_key(),
            SpecialKey::Space
        );
        assert_eq!(requests[1].command.as_ref().unwrap().id, Some(31));
        t.reply(kana("あつい"));
        t.reply(kana("あついｄ"));
        let edit = e.send_key(h, 'd'.into()).unwrap();
        assert!(edit.committed.is_none());
        assert_eq!(edit.preedit.text(), "あついｄ");
        let requests = t.take();
        assert_eq!(requests.len(), 2);
        assert_eq!(
            requests[0].key.as_ref().unwrap().special_key(),
            SpecialKey::Escape
        );
        assert_eq!(requests[1].key.as_ref().unwrap().key_code, Some('d' as u32));
    }

    #[test]
    fn pending_live_conversion_is_cancelled_by_context_or_submit() {
        let _guard = SCORER_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let (mut e, t, h) = start("live-cancel", "熱い");
        t.reply(kana("あつい"));
        e.send_key(h, 'i'.into()).unwrap();
        assert!(e.next_async_delay(h).is_some());
        e.set_context(h, "別の文", "").unwrap();
        assert!(e.poll_async(h).unwrap().is_none());
        t.reply(kana("あつい"));
        e.send_key(h, 'i'.into()).unwrap();
        e.send_action(h, EngineAction::Submit).unwrap();
        assert!(e.next_async_delay(h).is_none());
        assert_eq!(t.take().len(), 3);
    }

    fn window(focus: u32) -> commands::CandidateWindow {
        commands::CandidateWindow {
            size: 3,
            focused_index: Some(focus),
            candidate: [(11, "暑い"), (31, "熱い"), (74, "厚い")]
                .into_iter()
                .enumerate()
                .map(|(i, (id, text))| commands::candidate_window::Candidate {
                    index: i as u32,
                    id: Some(id),
                    value: text.into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    fn live_result(response: &str, focus: Option<u32>) -> (Backend, FakeTransport, SessionHandle) {
        let (mut e, t, h) = start("live-space", response);
        t.reply(kana("あつい"));
        assert!(e.send_key(h, 'i'.into()).unwrap().async_pending);

        let mut original = converted();
        original.all_candidate_words.as_mut().unwrap().focused_index = focus;
        t.reply(original);
        let mut corrected = converted();
        corrected.preedit.as_mut().unwrap().segment[0].value = response.into();
        t.reply(corrected);
        let preview = e.settle_async(h, Duration::from_secs(3)).unwrap().unwrap();
        assert_eq!(preview.preedit.text(), response);
        assert!(preview.zenz_applied);
        t.take();
        (e, t, h)
    }

    #[test]
    fn space_after_a_changed_live_preview_starts_at_the_original_candidate_once() {
        let _guard = SCORER_TEST.lock().unwrap_or_else(|e| e.into_inner());
        for via_action in [false, true] {
            let (mut e, t, h) = live_result("熱い", Some(0));
            t.reply(converted());
            let first = if via_action {
                e.send_action(h, EngineAction::Convert)
            } else {
                e.send_key(h, Key::Space.into())
            }
            .unwrap();
            assert!(first.consumed && first.committed.is_none());
            assert_eq!(first.preedit.text(), "暑い");
            assert!(e.next_async_delay(h).is_none());
            let requests = t.take();
            assert_eq!(requests.len(), 1);
            let restore = requests[0]
                .command
                .as_ref()
                .expect("restore original selection");
            assert_eq!(restore.r#type(), Command::HighlightCandidate);
            assert_eq!(restore.id, Some(11));

            let mut next = converted();
            next.preedit.as_mut().unwrap().segment[0].value = "熱い".into();
            next.candidate_window = Some(window(1));
            t.reply(next);
            let second = e.send_key(h, Key::Space.into()).unwrap();
            assert_eq!(second.candidates.unwrap().focused, Some(1));
            assert_eq!(second.preedit.text(), "熱い");
            assert_one_space(&t);
            t.reply(committed("熱い"));
            let result = e.send_key(h, Key::Enter.into()).unwrap();
            assert_eq!(result.committed.as_deref(), Some("熱い"));
            assert!(result.is_idle());
        }
    }

    #[test]
    fn space_advances_immediately_after_a_live_scorer_timeout() {
        let _guard = SCORER_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let (mut e, t, h) = start_script("live-timeout", "exec sleep 30");
        t.reply(kana("あつい"));
        assert!(e.send_key(h, 'i'.into()).unwrap().async_pending);

        let mut original = converted();
        original.all_candidate_words.as_mut().unwrap().focused_index = Some(0);
        original.candidate_window = Some(window(0));
        t.reply(original);
        let mut preview = e.poll_async(h).unwrap().unwrap();
        assert!(preview.async_pending);
        assert_eq!(preview.preedit.text(), "暑い");
        t.take();
        let started = std::time::Instant::now();
        assert!(e.poll_async(h).unwrap().is_none());
        let result = e.settle_async(h, Duration::from_secs(10)).unwrap().unwrap();
        assert!(started.elapsed() >= Duration::from_secs(5));
        preview.async_pending = false;
        assert_eq!(result, preview);
        assert!(!result.zenz_applied);
        assert_eq!(result.candidates.unwrap().focused, Some(0));
        assert!(t.take().is_empty());

        // No correction moved the focus, so neither press should restore it.
        for (index, text) in [(1, "熱い"), (2, "厚い")] {
            let mut next = converted();
            next.preedit.as_mut().unwrap().segment[0].value = text.into();
            next.candidate_window = Some(window(index));
            t.reply(next);
            let state = e.send_key(h, Key::Space.into()).unwrap();
            assert!(state.consumed && state.committed.is_none());
            assert_eq!(state.preedit.text(), text);
            assert_eq!(state.candidates.unwrap().focused, Some(index as usize));
            assert!(e.next_async_delay(h).is_none());
            assert_one_space(&t);
        }
        t.reply(committed("厚い"));
        let result = e.send_key(h, Key::Enter.into()).unwrap();
        assert_eq!(result.committed.as_deref(), Some("厚い"));
        assert!(result.is_idle());
        assert_eq!(sent(&t), [(CommandType::SendKey, Some(19))]);
    }

    fn assert_plain_space(e: &mut Backend, t: &FakeTransport, h: SessionHandle) {
        t.reply(converted());
        e.send_key(h, Key::Space.into()).unwrap();
        assert_one_space(t);
    }

    fn assert_one_space(t: &FakeTransport) {
        let requests = t.take();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].r#type(), CommandType::SendKey);
        let key = requests[0].key.as_ref().unwrap();
        assert_eq!(key.special_key(), commands::key_event::SpecialKey::Space);
        assert!(key.modifier_keys.is_empty());
    }

    #[test]
    fn space_advances_normally_for_an_unchanged_or_unknown_original_selection() {
        let _guard = SCORER_TEST.lock().unwrap_or_else(|e| e.into_inner());
        for (text, focus) in [("暑い", Some(0)), ("熱い", None), ("熱い", Some(2))] {
            let (mut e, t, h) = live_result(text, focus);
            assert_plain_space(&mut e, &t, h);
        }
    }

    #[test]
    fn an_explicit_selection_supersedes_the_live_preview() {
        let _guard = SCORER_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let (mut e, t, h) = live_result("熱い", Some(0));
        t.reply(converted());
        e.send_action(h, EngineAction::HighlightCandidate(CandidateId(74)))
            .unwrap();
        assert_eq!(t.take()[0].command.as_ref().unwrap().id, Some(74));
        assert_plain_space(&mut e, &t, h);
    }

    #[test]
    fn shift_space_keeps_its_modifier_and_ends_the_preview() {
        use commands::key_event::{ModifierKey, SpecialKey};
        let _guard = SCORER_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let (mut e, t, h) = live_result("熱い", Some(0));
        t.reply(converted());
        e.send_key(h, trimasel_conversion::KeyStroke::shifted(Key::Space))
            .unwrap();
        let requests = t.take();
        assert_eq!(requests.len(), 1);
        let key = requests[0].key.as_ref().unwrap();
        assert_eq!(key.special_key(), SpecialKey::Space);
        assert_eq!(key.modifier_keys, [ModifierKey::Shift as i32]);
        assert_plain_space(&mut e, &t, h);
    }

    #[test]
    fn failed_or_malformed_corrections_preserve_the_visible_candidates() {
        let _guard = SCORER_TEST.lock().unwrap_or_else(|e| e.into_inner());
        for (name, output) in [
            ("failed-exit", "printf '熱い'; exit 1"),
            ("invalid-utf8", r"printf '熱い\377'"),
            ("empty-output", "exit 0"),
        ] {
            let (mut e, t, h) = start_script(name, output);
            let mut reply = converted();
            reply.candidate_window = Some(window(0));
            t.reply(reply);
            let mut original = e.send_action(h, EngineAction::Convert).unwrap();
            assert!(original.async_pending);
            assert_eq!(original.candidates.as_ref().unwrap().candidates.len(), 3);
            t.take();

            // The scorer started. A launch error would return the fallback immediately.
            assert!(e.poll_async(h).unwrap().is_none(), "{name}");
            let result = e.settle_async(h, Duration::from_secs(3)).unwrap().unwrap();
            original.async_pending = false;
            assert_eq!(result, original, "{name}");
            assert!(e.next_async_delay(h).is_none());
            assert!(t.take().is_empty(), "{name}");
        }
    }

    #[test]
    fn scorer_timeout_keeps_the_original_commit_and_allows_the_next_word() {
        let _guard = SCORER_TEST.lock().unwrap_or_else(|e| e.into_inner());
        // Replace the shell so cancelling the scorer also stops the sleeper.
        let (mut e, t, h) = start_script("timeout", "exec sleep 30");
        let mut reply = converted();
        reply.candidate_window = Some(window(0));
        t.reply(reply);
        let mut original = e.send_action(h, EngineAction::Convert).unwrap();
        assert!(original.async_pending);
        t.take();

        let started = std::time::Instant::now();
        assert!(e.poll_async(h).unwrap().is_none());
        let result = e.settle_async(h, Duration::from_secs(10)).unwrap().unwrap();
        assert!(started.elapsed() >= Duration::from_secs(5));
        original.async_pending = false;
        assert_eq!(result, original);
        assert!(e.next_async_delay(h).is_none());
        assert!(t.take().is_empty());

        t.reply(committed("暑い"));
        let submitted = e.send_action(h, EngineAction::Submit).unwrap();
        assert_eq!(submitted.committed.as_deref(), Some("暑い"));
        assert_eq!(sent(&t), [(CommandType::SendCommand, Some(19))]);

        t.reply(kana("あ"));
        let next = e.send_key(h, 'a'.into()).unwrap();
        assert_eq!(next.preedit.text(), "あ");
        assert!(next.committed.is_none());
        assert!(next.async_pending);
        assert_eq!(sent(&t), [(CommandType::SendKey, Some(19))]);
    }

    #[test]
    fn ranking_highlights_the_original_id_and_submits_once() {
        let _guard = SCORER_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let (mut e, t, h) = prepare("match", "熱い");
        let mut reply = converted();
        reply.preedit.as_mut().unwrap().segment[0].value = "熱い".into();
        reply.candidate_window = Some(window(1));
        t.reply(reply);
        let state = e.settle_async(h, Duration::from_secs(3)).unwrap().unwrap();
        assert!(state.zenz_applied);
        assert_eq!(state.preedit.text(), "熱い");
        let list = state.candidates.unwrap();
        assert_eq!(list.focused, Some(0));
        assert_eq!(
            list.candidates.iter().map(|c| c.id.0).collect::<Vec<_>>(),
            [31, 11, 74]
        );
        let requests = t.take();
        assert_eq!(requests.len(), 1);
        let command = requests[0].command.as_ref().unwrap();
        assert_eq!(command.r#type(), Command::HighlightCandidate);
        assert_eq!(command.id, Some(31));
        t.reply(Output {
            result: Some(commands::Result {
                r#type: commands::result::ResultType::String as i32,
                value: "熱い".into(),
                ..Default::default()
            }),
            ..Default::default()
        });
        assert_eq!(
            e.send_action(h, EngineAction::Submit)
                .unwrap()
                .committed
                .as_deref(),
            Some("熱い")
        );
        assert_eq!(t.take().len(), 1);
        assert!(e.next_async_delay(h).is_none());
    }

    #[test]
    fn refused_helper_keeps_the_original_choice_and_server() {
        let _guard = SCORER_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let supervisor = FakeSupervisor {
            deny_helper: true,
            ..Default::default()
        };
        // A valid scorer is present. The supervisor alone rejects the launch.
        let (mut e, t, h) = start_with_supervisor("denied", "printf '熱い'", supervisor);
        t.reply(converted());
        assert!(
            e.send_action(h, EngineAction::Convert)
                .unwrap()
                .async_pending
        );
        t.take();
        let original = e.poll_async(h).unwrap().expect("immediate fallback");
        assert_eq!(original.preedit.text(), "暑い");
        assert!(original.committed.is_none() && !original.zenz_applied && !original.async_pending);
        assert!(e.next_async_delay(h).is_none());
        assert!(t.take().is_empty());
        assert_eq!(e.server_pid(), Some(SERVER_PID));
    }

    #[test]
    fn missing_scorer_and_manual_candidate_browsing_keep_mozc_in_control() {
        let _guard = SCORER_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let (mut e, t, h) = prepare("missing-scorer", "熱い");
        std::fs::remove_file(e.config().server_dir.join(trimasel_mozc::LOCAL_ZENZ_SCORER)).unwrap();
        let original = e.poll_async(h).unwrap().unwrap();
        assert!(!original.async_pending && !original.zenz_applied);
        assert_eq!(original.preedit.text(), "暑い");
        assert!(t.take().is_empty());
        t.reply(converted());
        assert!(!e.send_key(h, Key::Space.into()).unwrap().async_pending);
        assert!(e.next_async_delay(h).is_none());
    }

    #[test]
    fn unknown_output_does_not_reach_mozc() {
        let _guard = SCORER_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let (mut e, t, h) = prepare("unknown", "熱いです");
        let state = e.settle_async(h, Duration::from_secs(3)).unwrap().unwrap();
        assert_eq!(state.preedit.text(), "暑い");
        assert!(!state.async_pending && !state.zenz_applied);
        assert!(t.take().is_empty());
    }

    #[test]
    fn clearing_history_cancels_running_and_scheduled_local_work_across_sessions() {
        let _guard = SCORER_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let (mut e, t, ranking) = prepare("clear-local-ranking", "熱い");
        t.reply(Output {
            id: Some(20),
            ..Output::default()
        });
        let typing = e.create_session().unwrap();
        t.reply(kana("あつい"));
        assert!(e.send_key(typing, 'i'.into()).unwrap().async_pending);
        assert!(e.poll_async(ranking).unwrap().is_none());
        for session in [ranking, typing] {
            assert!(e.next_async_delay(session).is_some());
        }
        t.take();

        e.clear_user_history().unwrap();
        assert_eq!(
            sent(&t),
            [
                (CommandType::ClearUserHistory, None),
                (CommandType::ClearUserPrediction, None),
            ]
        );
        for session in [ranking, typing] {
            assert!(e.next_async_delay(session).is_none());
            assert!(e.poll_async(session).unwrap().is_none());
        }
        assert!(t.take().is_empty());

        // Clearing history must not permanently disable live conversion.
        t.reply(kana("あつい"));
        assert!(e.send_key(typing, 'i'.into()).unwrap().async_pending);
    }

    #[test]
    fn editing_or_changing_context_cancels_a_running_request() {
        let _guard = SCORER_TEST.lock().unwrap_or_else(|e| e.into_inner());
        for name in ["edit", "context", "selection", "delete", "settings"] {
            let (mut e, t, h) = prepare(name, "熱い");
            assert!(e.poll_async(h).unwrap().is_none());
            match name {
                "edit" => {
                    e.send_key(h, Key::Backspace.into()).unwrap();
                }
                "selection" => {
                    e.send_action(h, EngineAction::SelectCandidate(CandidateId(74)))
                        .unwrap();
                }
                "delete" => e.delete_session(h).unwrap(),
                "settings" => e
                    .zenz()
                    .unwrap()
                    .apply_zenz_settings(&ZenzSettings::default())
                    .unwrap(),
                _ => e.set_context(h, "別の文", "").unwrap(),
            }
            assert!(e.next_async_delay(h).is_none());
            assert!(!t.take().iter().any(|i| {
                i.command
                    .as_ref()
                    .is_some_and(|c| c.r#type() == Command::HighlightCandidate)
            }));
        }
    }
}
