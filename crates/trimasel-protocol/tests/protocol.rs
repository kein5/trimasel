//! Protocol tests against the session server, without I/O.
//!
//! They cover every `v1` message, malformed frames, the single-session
//! rule (`superseded`), abrupt disconnects, drafts (D6), and the field
//! context rules (normal fields reach the engine; password fields never do).

use std::time::{Duration, Instant};

use trimasel_conversion::{Key, KeyStroke, Modifiers, SessionHandle};
use trimasel_protocol::frame::FrameError;
use trimasel_protocol::message::*;
use trimasel_protocol::server::{ConnId, HostEvent, Output, ProtocolServer, ServerConfig};
use trimasel_protocol::testing::{EchoEngine, EngineCall, EngineLog};

struct Harness {
    server: ProtocolServer<EchoEngine>,
    log: EngineLog,
    now: Instant,
}

impl Harness {
    fn new() -> Self {
        Self::with(ServerConfig::default())
    }

    fn with(config: ServerConfig) -> Self {
        let engine = EchoEngine::new();
        let log = engine.log();
        let now = Instant::now();
        Self {
            server: ProtocolServer::new(engine, config, now),
            log,
            now,
        }
    }

    fn calls(&self) -> Vec<EngineCall> {
        self.log.lock().unwrap().clone()
    }

    fn clear_log(&self) {
        self.log.lock().unwrap().clear();
    }

    fn connect(&mut self, conn: ConnId) -> Output {
        self.server.connect(conn, self.now)
    }

    fn raw(&mut self, conn: ConnId, frame: &str) -> Output {
        self.server.receive(conn, Ok(frame), self.now)
    }

    fn send(&mut self, conn: ConnId, message: ClientMessage) -> Output {
        let frame = message.encode();
        self.raw(conn, &frame)
    }

    /// Connects and completes the handshake.
    fn client(&mut self, conn: ConnId, name: &str) {
        assert!(self.connect(conn).messages.is_empty());
        let out = self.send(
            conn,
            ClientMessage::Hello(Hello {
                client_name: name.into(),
                client_version: Some("test".into()),
                capabilities: vec![],
            }),
        );
        assert!(matches!(only(&out, conn), ServerMessage::Welcome(_)));
    }

    fn open(&mut self, conn: ConnId, session: &str, field: &str) -> Output {
        self.open_with(conn, open_msg(session, field))
    }

    fn open_with(&mut self, conn: ConnId, open: OpenKeyboard) -> Output {
        self.send(conn, ClientMessage::OpenKeyboard(open))
    }

    fn key(&mut self, key: impl Into<KeyStroke>) -> Output {
        self.server.key(key.into())
    }

    fn type_text(&mut self, text: &str) -> Vec<Output> {
        text.chars().map(|c| self.key(c)).collect()
    }

    fn ack(&mut self, conn: ConnId, session: &str, commit_id: u64, accepted: bool) -> Output {
        self.send(
            conn,
            ClientMessage::CommitAck(CommitAck {
                session_id: session.into(),
                commit_id,
                accepted,
                updated_text: None,
                updated_cursor_pos: None,
            }),
        )
    }

    fn close(&mut self, conn: ConnId, session: &str) -> Output {
        self.send(
            conn,
            ClientMessage::CloseKeyboard(CloseKeyboard {
                session_id: session.into(),
                reason: CloseRequestReason::FieldClosed,
            }),
        )
    }
}

fn open_msg(session: &str, field: &str) -> OpenKeyboard {
    OpenKeyboard {
        session_id: session.into(),
        request_id: None,
        field_id: field.into(),
        initial_text: String::new(),
        cursor_pos: None,
        selection_end: None,
        field_hint: FieldHint::Chat,
        purpose: None,
        max_length: None,
        anchor_pose: None,
    }
}

/// Messages sent to `conn`.
fn to(out: &Output, conn: ConnId) -> Vec<ServerMessage> {
    out.messages
        .iter()
        .filter(|(c, _)| *c == conn)
        .map(|(_, m)| m.clone())
        .collect()
}

/// The single message sent to `conn`.
fn only(out: &Output, conn: ConnId) -> ServerMessage {
    let m = to(out, conn);
    assert_eq!(m.len(), 1, "{:?}", out.messages);
    m.into_iter().next().unwrap()
}

fn error_of(m: &ServerMessage) -> &ErrorMessage {
    match m {
        ServerMessage::Error(e) => e,
        other => panic!("expected error, got {other:?}"),
    }
}

fn commits(out: &Output) -> Vec<Commit> {
    out.messages
        .iter()
        .filter_map(|(_, m)| match m {
            ServerMessage::Commit(c) => Some(c.clone()),
            _ => None,
        })
        .collect()
}

fn compositions(out: &Output) -> Vec<CompositionUpdate> {
    out.messages
        .iter()
        .filter_map(|(_, m)| match m {
            ServerMessage::CompositionUpdate(c) => Some(c.clone()),
            _ => None,
        })
        .collect()
}

fn closed(out: &Output, conn: ConnId) -> KeyboardClosed {
    to(out, conn)
        .into_iter()
        .find_map(|m| match m {
            ServerMessage::KeyboardClosed(k) => Some(k),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no keyboard_closed for {conn}: {:?}", out.messages))
}

// ----- handshake, liveness, and errors -----------------------------------

#[test]
fn hello_is_answered_with_welcome() {
    let mut h = Harness::new();
    h.connect(1);
    let out = h.send(
        1,
        ClientMessage::Hello(Hello {
            client_name: "astarot".into(),
            client_version: None,
            capabilities: vec!["later".into()],
        }),
    );
    let ServerMessage::Welcome(w) = only(&out, 1) else {
        panic!()
    };
    assert_eq!(w.protocol_version, 1);
    assert_eq!(w.server_version, env!("CARGO_PKG_VERSION"));
    assert_eq!(w.engine_status, EngineStatus::Ready);
    for cap in ["composition_update", "edit_mode", "submit_field"] {
        assert!(w.capabilities.iter().any(|c| c == cap), "{cap}");
    }
}

#[test]
fn second_hello_and_bad_client_name_are_rejected() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let out = h.send(
        1,
        ClientMessage::Hello(Hello {
            client_name: "again".into(),
            client_version: None,
            capabilities: vec![],
        }),
    );
    assert_eq!(error_of(&only(&out, 1)).code, ErrorCode::InvalidMessage);
    h.connect(2);
    let out = h.raw(2, r#"{"v":1,"type":"hello","client_name":""}"#);
    assert_eq!(error_of(&only(&out, 2)).code, ErrorCode::InvalidMessage);
}

#[test]
fn hello_counts_unicode_scalars_and_allows_retry_after_invalid_lengths() {
    let mut h = Harness::new();
    h.connect(1);
    let hello = |name_len, version_len| {
        ClientMessage::Hello(Hello {
            client_name: "🦀".repeat(name_len),
            client_version: Some("版".repeat(version_len)),
            capabilities: vec![],
        })
    };
    for invalid in [hello(129, 256), hello(128, 257)] {
        let reply = only(&h.send(1, invalid), 1);
        let error = error_of(&reply);
        assert_eq!(error.code, ErrorCode::InvalidMessage);
        assert!(error.recoverable);
    }
    assert!(matches!(
        only(&h.send(1, hello(128, 256)), 1),
        ServerMessage::Welcome(_)
    ));
}

#[test]
fn empty_optional_labels_preserve_the_empty_request_id() {
    let mut h = Harness::new();
    h.connect(1);
    let hello = ClientMessage::Hello(Hello {
        client_name: "client".into(),
        client_version: Some(String::new()),
        capabilities: vec![],
    });
    assert!(matches!(
        only(&h.send(1, hello), 1),
        ServerMessage::Welcome(_)
    ));
    let mut open = open_msg("session", "field");
    open.request_id = Some(String::new());
    open.purpose = Some(String::new());
    let out = h.open_with(1, open);
    assert!(matches!(
        to(&out, 1).first(),
        Some(ServerMessage::KeyboardOpened(msg)) if msg.request_id.as_deref() == Some("")
    ));
}

#[test]
fn messages_before_hello_need_the_handshake() {
    let mut h = Harness::new();
    h.connect(1);
    for request_id in [Some("要求-42"), Some(""), None] {
        let mut open = open_msg("s1", "chat");
        open.request_id = request_id.map(str::to_owned);
        let reply = only(&h.open_with(1, open), 1);
        let error = error_of(&reply);
        assert_eq!(error.code, ErrorCode::HandshakeRequired);
        assert_eq!(error.session_id.as_deref(), Some("s1"));
        assert_eq!(error.request_id.as_deref(), request_id);
        assert!(error.recoverable);
        assert!(h.server.active_session().is_none());
    }
    for out in [h.ack(1, "s1", 1, true), h.close(1, "s1")] {
        let reply = only(&out, 1);
        let error = error_of(&reply);
        assert_eq!(error.code, ErrorCode::HandshakeRequired);
        assert_eq!(error.session_id.as_deref(), Some("s1"));
        assert!(error.request_id.is_none());
    }
    // ping works without a handshake.
    let out = h.send(1, ClientMessage::Ping(Ping { ts_ms: 42 }));
    assert_eq!(only(&out, 1), ServerMessage::Pong(Ping { ts_ms: 42 }));
}

#[test]
fn ping_is_answered_and_pong_and_error_are_silent() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let out = h.send(1, ClientMessage::Ping(Ping { ts_ms: 7 }));
    assert_eq!(only(&out, 1), ServerMessage::Pong(Ping { ts_ms: 7 }));
    assert!(
        h.send(1, ClientMessage::Pong(Ping { ts_ms: 1 }))
            .messages
            .is_empty()
    );
    let out = h.send(
        1,
        ClientMessage::Error(ErrorMessage {
            code: ErrorCode::InvalidMessage,
            message: "client-side problem".into(),
            session_id: None,
            request_id: None,
            recoverable: true,
        }),
    );
    assert!(out.messages.is_empty());
    // Even a malformed `error` is never answered with an `error`.
    assert!(
        h.raw(1, r#"{"v":1,"type":"error","code":5}"#)
            .messages
            .is_empty()
    );
}

#[test]
fn unrepresentable_peer_deadlines_do_not_hide_other_wakeups() {
    let interval = Duration::from_secs(5);
    let mut h = Harness::with(ServerConfig {
        peer_timeout: Duration::MAX,
        ping_interval: interval,
        ..ServerConfig::default()
    });
    h.client(1, "first");
    h.now += interval;
    assert!(matches!(
        only(&h.server.poll(h.now), 1),
        ServerMessage::Ping(_)
    ));
    assert_eq!(h.server.next_wakeup(h.now), None);

    h.client(2, "second");
    assert_eq!(h.server.next_wakeup(h.now), Some(h.now + interval));
    assert!(matches!(
        only(&h.server.poll(h.now + interval), 2),
        ServerMessage::Ping(_)
    ));

    let mut h = Harness::with(ServerConfig {
        peer_timeout: Duration::MAX,
        ping_interval: Duration::MAX,
        ..ServerConfig::default()
    });
    h.client(1, "silent");
    assert_eq!(h.server.next_wakeup(h.now), None);
}

#[test]
fn peer_timeout_can_expire_before_the_first_ping() {
    let timeout = Duration::from_secs(2);
    let mut h = Harness::with(ServerConfig {
        peer_timeout: timeout,
        ping_interval: Duration::from_secs(10),
        ..ServerConfig::default()
    });
    h.client(1, "silent");
    let deadline = h.now + timeout;
    assert_eq!(h.server.next_wakeup(h.now), Some(deadline));
    let out = h.server.poll(deadline);
    assert_eq!(out.disconnect, vec![1]);
    assert!(out.messages.is_empty());
    assert_eq!(h.server.next_wakeup(deadline), None);
}

#[test]
fn server_pings_a_silent_client_and_drops_a_dead_one() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    h.open(1, "s1", "chat");
    let cfg = h.server.config().clone();
    assert_eq!(h.server.next_wakeup(h.now), Some(h.now + cfg.ping_interval));

    let out = h.server.poll(h.now + cfg.ping_interval);
    assert!(matches!(only(&out, 1), ServerMessage::Ping(_)));
    // A pong (any frame) proves the client is alive.
    h.now += cfg.ping_interval + Duration::from_secs(1);
    h.send(1, ClientMessage::Pong(Ping { ts_ms: 0 }));
    assert!(h.server.poll(h.now).messages.is_empty());

    // Silence past the peer timeout disconnects and frees the keyboard.
    let out = h.server.poll(h.now + cfg.peer_timeout);
    assert_eq!(out.disconnect, vec![1]);
    assert!(out.events.iter().any(|e| matches!(
        e,
        HostEvent::Closed {
            reason: CloseReason::ClientClosed,
            ..
        }
    )));
    assert!(h.server.active_session().is_none());
    assert_eq!(h.server.connection_count(), 0);
}

#[test]
fn malformed_frames_are_rejected_and_the_connection_continues() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let frames = [
        "this is not json",
        "[]",
        r#"{"type":"ping","ts_ms":1}"#,
        r#"{"v":"1","type":"ping","ts_ms":1}"#,
        r#"{"v":1,"ts_ms":1}"#,
        r#"{"v":1,"type":"teleport"}"#,
        r#"{"v":1,"type":"ping"}"#,
        r#"{"v":1,"type":"open_keyboard","session_id":"s","field_id":"f","cursor_pos":-1}"#,
        r#"{"v":1,"type":"open_keyboard","session_id":"s","field_id":"f","field_hint":"secret"}"#,
        r#"{"v":1,"type":"commit_ack","session_id":"s","commit_id":"1","accepted":true}"#,
    ];
    for frame in frames {
        let out = h.raw(1, frame);
        let e = only(&out, 1);
        let e = error_of(&e);
        assert_eq!(e.code, ErrorCode::InvalidMessage, "{frame}");
        assert!(e.recoverable, "{frame}");
        assert!(out.disconnect.is_empty(), "{frame}");
    }
    let out = h.server.receive(1, Err(&FrameError::InvalidUtf8), h.now);
    assert_eq!(error_of(&only(&out, 1)).code, ErrorCode::InvalidMessage);
    let out = h.server.receive(1, Err(&FrameError::TooLarge), h.now);
    assert_eq!(error_of(&only(&out, 1)).code, ErrorCode::FrameTooLarge);
    // The connection still works.
    let out = h.send(1, ClientMessage::Ping(Ping { ts_ms: 3 }));
    assert_eq!(only(&out, 1), ServerMessage::Pong(Ping { ts_ms: 3 }));
    // The ids of a rejected frame are echoed when they can be read.
    let out = h.raw(
        1,
        r#"{"v":1,"type":"open_keyboard","session_id":"s9","request_id":"r9"}"#,
    );
    let e = only(&out, 1);
    let e = error_of(&e);
    assert_eq!(e.session_id.as_deref(), Some("s9"));
    assert_eq!(e.request_id.as_deref(), Some("r9"));
}

#[test]
fn unsupported_version_closes_the_connection() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    h.open(1, "s1", "chat");
    let out = h.raw(1, r#"{"v":2,"type":"ping","ts_ms":1}"#);
    let e = only(&out, 1);
    let e = error_of(&e);
    assert_eq!(e.code, ErrorCode::UnsupportedVersion);
    assert!(!e.recoverable);
    assert_eq!(out.disconnect, vec![1]);
    assert!(h.server.active_session().is_none());
}

#[test]
fn too_many_connections_get_busy() {
    let mut h = Harness::with(ServerConfig {
        max_connections: 1,
        ..ServerConfig::default()
    });
    h.client(1, "astarot");
    let out = h.connect(2);
    let e = only(&out, 2);
    assert_eq!(error_of(&e).code, ErrorCode::Busy);
    assert_eq!(out.disconnect, vec![2]);
}

// ----- the full session flow --------------------------------------------

#[test]
fn full_session_hello_open_compose_commit_ack_close() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s1", "chat-box");
    open.request_id = Some("r1".into());
    open.initial_text = "Hi ".into();
    let out = h.open_with(1, open);
    assert_eq!(
        only(&out, 1),
        ServerMessage::KeyboardOpened(KeyboardOpened {
            session_id: "s1".into(),
            request_id: Some("r1".into()),
        })
    );
    let HostEvent::Opened(info) = &out.events[0] else {
        panic!("{:?}", out.events)
    };
    assert_eq!(info.field_id, "chat-box");
    assert_eq!(info.client_name, "astarot");
    assert_eq!(info.preceding_text, "Hi ");

    // Typing produces live composition updates.
    let outs = h.type_text("abc");
    let last = compositions(&outs[2]);
    assert_eq!(
        last,
        vec![CompositionUpdate {
            session_id: "s1".into(),
            preedit: "abc".into(),
            segments: vec![Segment {
                text: "abc".into(),
                style: SegmentStyle::Underline,
            }],
            active_segment: None,
            cursor: 3,
        }]
    );
    assert!(commits(&outs[2]).is_empty());

    // "Conversion" focuses the segment.
    let out = h.key(Key::Space);
    let c = &compositions(&out)[0];
    assert_eq!(c.preedit, "ABC");
    assert_eq!(c.active_segment, Some(0));
    assert_eq!(c.segments[0].style, SegmentStyle::Highlight);

    // Enter commits; the composition is cleared.
    let out = h.key(Key::Enter);
    assert_eq!(
        commits(&out),
        vec![Commit {
            session_id: "s1".into(),
            commit_id: 1,
            text: "ABC".into(),
            edit_mode: EditMode::InsertAtCursor,
            submit_field: false,
            cursor_pos: None,
        }]
    );
    assert_eq!(compositions(&out)[0].preedit, "");
    // The commit is sent before the composition is cleared.
    assert!(matches!(out.messages[0].1, ServerMessage::Commit(_)));

    // The acknowledgement refreshes the conversion context.
    h.clear_log();
    let out = h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: 1,
            accepted: true,
            updated_text: Some("Hi ABC".into()),
            updated_cursor_pos: Some(6),
        }),
    );
    assert!(out.messages.is_empty());
    assert!(h.calls().iter().any(|c| matches!(
        c,
        EngineCall::SetContext { preceding, .. } if preceding == "Hi ABC"
    )));

    // The client closes the field.
    h.clear_log();
    let out = h.close(1, "s1");
    assert_eq!(
        closed(&out, 1),
        KeyboardClosed {
            session_id: "s1".into(),
            reason: CloseReason::ClientClosed,
            has_draft: false,
        }
    );
    assert!(h.server.active_session().is_none());
    assert!(
        h.calls()
            .iter()
            .any(|c| matches!(c, EngineCall::DeleteSession(_)))
    );
    // A late close for the same session is not an error.
    assert!(h.close(1, "s1").messages.is_empty());
}

#[test]
fn enter_outside_a_composition_submits_or_inserts_a_newline() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    h.open(1, "s1", "chat");
    let out = h.key(Key::Enter);
    let c = commits(&out);
    assert_eq!(c.len(), 1);
    assert!(c[0].submit_field);
    assert_eq!(c[0].text, "");
    assert_eq!(closed(&out, 1).reason, CloseReason::Submitted);

    let mut open = open_msg("s2", "notes");
    open.field_hint = FieldHint::Multiline;
    h.open_with(1, open);
    let out = h.key(Key::Enter);
    assert_eq!(commits(&out)[0].text, "\n");
    assert!(!commits(&out)[0].submit_field);
    assert!(h.server.active_session().is_some());

    // The send key commits a pending composition first.
    h.type_text("ok");
    let out = h.server.submit();
    let c = commits(&out);
    assert_eq!(
        c.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(),
        ["ok", ""]
    );
    assert!(c[1].submit_field);
}

#[test]
fn send_waits_for_the_pending_composition_to_commit() {
    use trimasel_conversion::{ConversionEngine, EngineAction};

    for stopped in [false, true] {
        let mut h = Harness::new();
        h.client(1, "astarot");
        h.open(1, "s1", "chat");
        h.type_text("draft");
        if stopped {
            h.server.engine_mut().stop();
        } else {
            let EngineCall::CreateSession(session) = h.calls()[0] else {
                panic!("expected a session");
            };
            h.server
                .engine_mut()
                .send_action(session, EngineAction::Revert)
                .unwrap();
        }

        let out = h.server.submit();
        assert!(commits(&out).is_empty(), "stopped={stopped}: {out:?}");
        assert_eq!(h.server.active_state().unwrap().preedit.text(), "draft");
    }
}

#[test]
fn submit_can_keep_the_keyboard_open() {
    let mut h = Harness::with(ServerConfig {
        close_on_submit: false,
        ..ServerConfig::default()
    });
    h.client(1, "astarot");
    h.open(1, "s1", "chat");
    let out = h.key(Key::Enter);
    assert!(commits(&out)[0].submit_field);
    assert!(h.server.active_session().is_some());
}

#[test]
fn selection_and_deletions_outside_a_composition() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s1", "f");
    open.initial_text = "hello world".into();
    open.cursor_pos = Some(6);
    open.selection_end = Some(11);
    h.open_with(1, open);
    // The selection is replaced by the first commit.
    h.type_text("you");
    let out = h.key(Key::Enter);
    assert_eq!(commits(&out)[0].edit_mode, EditMode::ReplaceSelection);
    assert_eq!(commits(&out)[0].text, "you");

    // Backspace outside a composition rewrites the field.
    let out = h.key(Key::Backspace);
    let c = &commits(&out)[0];
    assert_eq!(c.edit_mode, EditMode::ReplaceAll);
    assert_eq!(c.text, "hello yo");
    assert_eq!(c.cursor_pos, Some(8));

    // Arrows outside a composition are reported to the overlay.
    let out = h.key(Key::Left);
    assert!(out.messages.is_empty());
    assert_eq!(
        out.events,
        vec![
            HostEvent::State(Default::default()),
            HostEvent::KeyUnhandled(Key::Left.into())
        ]
    );

    // After a refusal without updated_text the model is unreliable, so a
    // deletion is not sent.
    h.ack(1, "s1", 1, true);
    h.ack(1, "s1", 2, false);
    let out = h.key(Key::Backspace);
    assert!(commits(&out).is_empty());
    assert!(
        out.events
            .contains(&HostEvent::KeyUnhandled(Key::Backspace.into()))
    );
}

#[test]
fn a_refusal_with_updated_text_restores_deletions_after_a_stale_field() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s1", "chat");
    open.initial_text = "abcd".into();
    h.open_with(1, open);
    let first = commits(&h.key(Key::Backspace))[0].commit_id;
    let second = commits(&h.key(Key::Backspace))[0].commit_id;

    h.ack(1, "s1", first, false);
    assert!(commits(&h.key(Key::Backspace)).is_empty());
    h.clear_log();
    h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: second,
            accepted: false,
            updated_text: Some("前🙂後".into()),
            updated_cursor_pos: Some(2),
        }),
    );
    assert_eq!(h.server.active_session().unwrap().preceding_text, "前🙂");
    assert!(h.calls().contains(&EngineCall::SetContext {
        session: SessionHandle(1),
        preceding: "前🙂".into(),
        following: "後".into(),
    }));
    let edits = commits(&h.key(Key::Backspace));
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].edit_mode, EditMode::ReplaceAll);
    assert_eq!(edits[0].text, "前後");
    assert_eq!(edits[0].cursor_pos, Some(1));
}

#[test]
fn older_acks_cannot_undo_a_newer_field_report() {
    for accepted in [true, false] {
        let mut h = Harness::new();
        h.client(1, "astarot");
        let mut open = open_msg("s1", "chat");
        open.initial_text = "ab".into();
        h.open_with(1, open);
        h.type_text("c");
        let first = commits(&h.key(Key::Enter))[0].commit_id;
        let second = commits(&h.key(Key::Backspace))[0].commit_id;
        for (commit_id, accepted, text) in [
            (second, true, Some("ab")),
            (first, accepted, accepted.then_some("abc")),
        ] {
            let out = h.send(
                1,
                ClientMessage::CommitAck(CommitAck {
                    session_id: "s1".into(),
                    commit_id,
                    accepted,
                    updated_text: text.map(str::to_owned),
                    updated_cursor_pos: None,
                }),
            );
            assert!(out.messages.is_empty());
        }
        assert_eq!(h.server.active_session().unwrap().preceding_text, "ab");
        if !accepted {
            assert_eq!(h.server.active_session().unwrap().undelivered, vec!["c"]);
        }
        let edits = commits(&h.key(Key::Backspace));
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].text, "a");
        assert_eq!(edits[0].cursor_pos, Some(1));
    }
}

#[test]
fn an_earlier_field_report_cannot_undo_a_pending_replacement() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s1", "chat");
    open.initial_text = "abcd".into();
    h.open_with(1, open);
    let first = commits(&h.key(Key::Backspace))[0].commit_id;
    let second = commits(&h.key(Key::Backspace))[0].commit_id;
    let mut report_then_backspace = |commit_id, text: &str| {
        h.send(
            1,
            ClientMessage::CommitAck(CommitAck {
                session_id: "s1".into(),
                commit_id,
                accepted: true,
                updated_text: Some(text.into()),
                updated_cursor_pos: None,
            }),
        );
        commits(&h.key(Key::Backspace)).remove(0)
    };
    assert_eq!(report_then_backspace(first, "abc").text, "a");
    let fourth = report_then_backspace(second, "ab");
    assert_eq!(fourth.text, "");
    assert_eq!(report_then_backspace(fourth.commit_id, "前🙂").text, "前");
}

#[test]
fn an_earlier_field_report_replays_pending_insertions() {
    // Chat field with cursor in the middle and multiple pipelined inserts.
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s1", "chat");
    open.initial_text = "前後".into();
    open.cursor_pos = Some(1);
    h.open_with(1, open);
    h.type_text("a");
    let first = commits(&h.key(Key::Enter))[0].commit_id;
    h.type_text("b");
    let _second = commits(&h.key(Key::Enter))[0].commit_id;
    h.type_text("c");
    let _third = commits(&h.key(Key::Enter))[0].commit_id;

    h.clear_log();
    h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: first,
            accepted: true,
            updated_text: Some("前a後".into()),
            updated_cursor_pos: Some(2),
        }),
    );
    assert_eq!(h.server.active_session().unwrap().preceding_text, "前abc");
    assert!(h.calls().contains(&EngineCall::SetContext {
        session: SessionHandle(1),
        preceding: "前abc".into(),
        following: "後".into(),
    }));
    let edit = commits(&h.key(Key::Backspace)).remove(0);
    assert_eq!(edit.edit_mode, EditMode::ReplaceAll);
    assert_eq!(edit.text, "前ab後");
    assert_eq!(edit.cursor_pos, Some(3));

    // A refused earlier insert with updated_text still drops the refused text
    // while keeping later pending inserts on top of the client snapshot.
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s2", "chat");
    open.initial_text = "前後".into();
    open.cursor_pos = Some(1);
    h.open_with(1, open);
    h.type_text("a");
    let first = commits(&h.key(Key::Enter))[0].commit_id;
    h.type_text("b");
    let _second = commits(&h.key(Key::Enter))[0].commit_id;

    h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s2".into(),
            commit_id: first,
            accepted: false,
            updated_text: Some("前後".into()),
            updated_cursor_pos: Some(1),
        }),
    );
    assert_eq!(h.server.active_session().unwrap().preceding_text, "前b");
    let edit = commits(&h.key(Key::Backspace)).remove(0);
    assert_eq!(edit.edit_mode, EditMode::ReplaceAll);
    assert_eq!(edit.text, "前後");
    assert_eq!(edit.cursor_pos, Some(1));

    // Direct fields commit one character per key and frequently pipeline acks.
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s3", "code");
    open.field_hint = FieldHint::AsciiOnly;
    h.open_with(1, open);
    let first = commits(&h.key('a'))[0].commit_id;
    let _second = commits(&h.key('b'))[0].commit_id;

    h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s3".into(),
            commit_id: first,
            accepted: true,
            updated_text: Some("a".into()),
            updated_cursor_pos: Some(1),
        }),
    );
    assert_eq!(h.server.active_session().unwrap().preceding_text, "ab");
    let edit = commits(&h.key(Key::Backspace)).remove(0);
    assert_eq!(edit.edit_mode, EditMode::ReplaceAll);
    assert_eq!(edit.text, "a");
    assert_eq!(edit.cursor_pos, Some(1));
}

#[test]
fn an_earlier_field_report_cannot_undo_a_pending_selection_replacement() {
    let mut h = Harness::with(ServerConfig {
        close_on_submit: false,
        ..ServerConfig::default()
    });
    h.client(1, "astarot");
    let mut open = open_msg("s1", "chat");
    open.initial_text = "hello world".into();
    open.cursor_pos = Some(6);
    open.selection_end = Some(11);
    h.open_with(1, open);
    let submit = commits(&h.key(Key::Enter))[0].commit_id;
    h.type_text("you");
    let replace = commits(&h.key(Key::Enter)).remove(0);
    assert_eq!(replace.edit_mode, EditMode::ReplaceSelection);

    h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: submit,
            accepted: true,
            updated_text: Some("hello world".into()),
            updated_cursor_pos: Some(6),
        }),
    );
    assert_eq!(
        h.server.active_session().unwrap().preceding_text,
        "hello you"
    );
    let edit = commits(&h.key(Key::Backspace)).remove(0);
    assert_eq!(edit.edit_mode, EditMode::ReplaceAll);
    assert_eq!(edit.text, "hello yo");
    assert_eq!(edit.cursor_pos, Some(8));
}

#[test]
fn older_text_cannot_reenable_deletion_after_a_newer_refusal() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s1", "chat");
    open.initial_text = "abcd".into();
    h.open_with(1, open);
    let first = commits(&h.key(Key::Backspace))[0].commit_id;
    let second = commits(&h.key(Key::Backspace))[0].commit_id;
    h.ack(1, "s1", second, false);
    h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: first,
            accepted: true,
            updated_text: Some("abc".into()),
            updated_cursor_pos: None,
        }),
    );
    assert_eq!(h.server.active_session().unwrap().preceding_text, "");
    assert!(commits(&h.key(Key::Backspace)).is_empty());
}

#[test]
fn both_delete_keys_collapse_a_reversed_selection_at_its_start() {
    for key in [Key::Backspace, Key::Delete] {
        let mut h = Harness::new();
        h.client(1, "astarot");
        let mut open = open_msg("s1", "f");
        open.initial_text = "前😀あ🌸後".into();
        open.cursor_pos = Some(4);
        open.selection_end = Some(2);
        h.open_with(1, open);

        let edits = commits(&h.key(key));
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].edit_mode, EditMode::ReplaceAll);
        assert_eq!(edits[0].text, "前😀後");
        assert_eq!(edits[0].cursor_pos, Some(2));
    }
}

#[test]
fn anchor_validation_reports_the_squared_norm_limit_and_preserves_accepted_poses() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s1", "chat");
    let pose = |w| AnchorPose {
        position: [0.0, 1.0, 0.0],
        orientation: [0.0, 0.0, 0.0, w],
    };
    for w in [1e-7, 1e-6] {
        open.anchor_pose = Some(pose(w));
        let reply = only(&h.open_with(1, open.clone()), 1);
        let error = error_of(&reply);
        assert_eq!(error.code, ErrorCode::InvalidField);
        assert!(error.message.contains("1e-12"), "{}", error.message);
        assert!(h.server.active_session().is_none());
    }

    open.anchor_pose = Some(pose(2.0));
    let out = h.open_with(1, open);
    let HostEvent::Opened(info) = &out.events[0] else {
        panic!("{:?}", out.events);
    };
    assert_eq!(info.anchor_pose, Some(pose(2.0)));
}

#[test]
fn invalid_field_descriptions_are_rejected() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut cases = Vec::new();
    let mut o = open_msg("s1", "f");
    o.initial_text = "abc".into();
    o.cursor_pos = Some(4);
    cases.push(o);
    let mut o = open_msg("s1", "f");
    o.initial_text = "abc".into();
    o.selection_end = Some(9);
    cases.push(o);
    cases.push(open_msg("s1", ""));
    cases.push(open_msg("", "f"));
    let mut o = open_msg("s1", "f");
    o.anchor_pose = Some(AnchorPose {
        position: [0.0, 1.0, 0.0],
        orientation: [0.0; 4],
    });
    cases.push(o);
    let mut o = open_msg("s1", "f");
    o.field_id = "x".repeat(257);
    cases.push(o);
    for mut open in cases {
        open.request_id = Some("req".into());
        let out = h.open_with(1, open.clone());
        let e = only(&out, 1);
        let e = error_of(&e);
        assert_eq!(e.code, ErrorCode::InvalidField, "{open:?}");
        assert_eq!(e.request_id.as_deref(), Some("req"));
        assert!(h.server.active_session().is_none());
    }
}

#[test]
fn unknown_sessions_and_commits_are_reported() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let out = h.close(1, "nope");
    assert_eq!(error_of(&only(&out, 1)).code, ErrorCode::UnknownSession);
    let out = h.ack(1, "nope", 1, true);
    assert_eq!(error_of(&only(&out, 1)).code, ErrorCode::UnknownSession);
    h.open(1, "s1", "f");
    let out = h.ack(1, "s1", 99, true);
    assert_eq!(error_of(&only(&out, 1)).code, ErrorCode::UnknownCommit);
    // Another connection cannot close or acknowledge this session.
    h.client(2, "other");
    let out = h.close(2, "s1");
    assert_eq!(error_of(&only(&out, 2)).code, ErrorCode::UnknownSession);
    assert!(h.server.active_session().is_some());
}

// ----- single session, supersede, disconnect ------------------------------

#[test]
fn a_new_open_supersedes_the_active_session() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    h.client(2, "other-app");
    h.open(1, "a1", "chat");
    h.type_text("xy");

    // Another client takes over.
    let out = h.open(2, "b1", "search");
    let k = closed(&out, 1);
    assert_eq!(k.session_id, "a1");
    assert_eq!(k.reason, CloseReason::Superseded);
    assert!(k.has_draft, "the composition is kept");
    assert!(matches!(only(&out, 2), ServerMessage::KeyboardOpened(_)));
    // keyboard_closed goes out before keyboard_opened.
    assert!(matches!(
        out.messages[0].1,
        ServerMessage::KeyboardClosed(_)
    ));
    assert_eq!(h.server.active_session().unwrap().session_id, "b1");

    // Keys now go to the new session only.
    let out = h.key('z');
    assert!(to(&out, 1).is_empty());
    assert_eq!(compositions(&out)[0].session_id, "b1");

    // The same client opening another field supersedes too.
    let out = h.open(2, "b2", "chat");
    assert_eq!(closed(&out, 2).reason, CloseReason::Superseded);
    // A late close of a superseded session is ignored.
    assert!(h.close(1, "a1").messages.is_empty());
    assert!(h.close(2, "b1").messages.is_empty());
}

#[test]
fn shutdown_releases_active_and_parked_sessions_without_promising_a_draft() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    h.open(1, "s1", "chat");
    h.type_text("parked");
    h.open(1, "s2", "notes");
    h.type_text("active");
    assert_eq!(h.server.draft_count(), 1);
    h.clear_log();

    let out = h.server.shutdown();
    assert_eq!(out.disconnect, [1]);
    assert_eq!(h.server.draft_count(), 0);
    assert!(!closed(&out, 1).has_draft);
    assert!(matches!(
        out.events.as_slice(),
        [HostEvent::Closed {
            reason: CloseReason::UserDismissed,
            has_draft: false,
            ..
        }]
    ));
    h.server.shutdown();
    for id in [1, 2] {
        let delete = EngineCall::DeleteSession(SessionHandle(id));
        assert_eq!(h.calls().iter().filter(|call| **call == delete).count(), 1);
    }
}

#[test]
fn abrupt_disconnect_frees_the_keyboard_and_keeps_the_draft() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    h.open(1, "s1", "chat");
    h.type_text("ab");

    let out = h.server.disconnect(1);
    assert!(out.messages.is_empty(), "nothing is sent to a gone client");
    assert_eq!(
        out.events,
        vec![HostEvent::Closed {
            session_id: "s1".into(),
            reason: CloseReason::ClientClosed,
            has_draft: true,
        }]
    );
    assert!(h.server.active_session().is_none());
    // A second disconnect event for the same connection is harmless.
    assert!(h.server.disconnect(1).events.is_empty());
    // Keys go nowhere now.
    assert_eq!(h.key('q').events, vec![HostEvent::KeyUnhandled('q'.into())]);

    // The client reconnects and opens the same field: the composition is
    // restored.
    h.client(3, "astarot");
    let out = h.open(3, "s2", "chat");
    assert_eq!(compositions(&out)[0].preedit, "ab");
    let out = h.key(Key::Enter);
    assert_eq!(commits(&out)[0].text, "ab");
    assert_eq!(commits(&out)[0].session_id, "s2");
}

// ----- drafts (D6) and commit_ack -----------------------------------------

#[test]
fn dismiss_keeps_the_draft_and_cancel_discards_it() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    h.open(1, "s1", "chat");
    h.type_text("draft");
    let out = h.server.dismiss();
    let k = closed(&out, 1);
    assert_eq!((k.reason, k.has_draft), (CloseReason::UserDismissed, true));
    assert_eq!(h.server.draft_count(), 1);

    // Another field has its own (empty) draft.
    let out = h.open(1, "s2", "other-field");
    assert!(compositions(&out).is_empty());
    h.server.dismiss();

    let out = h.open(1, "s3", "chat");
    assert_eq!(compositions(&out)[0].preedit, "draft");
    h.clear_log();
    let out = h.server.cancel();
    let k = closed(&out, 1);
    assert_eq!((k.reason, k.has_draft), (CloseReason::Cancelled, false));
    assert_eq!(h.server.draft_count(), 0);
    assert!(
        h.calls()
            .iter()
            .any(|c| matches!(c, EngineCall::DeleteSession(_)))
    );
    let out = h.open(1, "s4", "chat");
    assert!(compositions(&out).is_empty());
}

#[test]
fn refused_commits_are_kept_and_can_be_sent_again() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    h.open(1, "s1", "chat");
    h.type_text("long");
    h.key(Key::Enter);
    let out = h.ack(1, "s1", 1, false);
    assert!(out.messages.is_empty());
    assert_eq!(
        out.events,
        vec![
            HostEvent::ContextUpdated {
                preceding_text: String::new()
            },
            HostEvent::CommitRefused {
                revision: h.server.active_session().unwrap().retry_revision.clone(),
                index: 0,
                text: "long".into()
            },
        ]
    );
    assert_eq!(h.server.active_session().unwrap().undelivered, vec!["long"]);

    let out = h.close(1, "s1");
    assert!(closed(&out, 1).has_draft);
    let out = h.open(1, "s2", "chat");
    let HostEvent::Opened(info) = &out.events[0] else {
        panic!()
    };
    assert_eq!(info.undelivered, vec!["long"]);
    let out = h.server.resend_undelivered();
    assert_eq!(commits(&out)[0].text, "long");
    assert!(h.server.active_session().unwrap().undelivered.is_empty());

    // Clear discards undelivered texts too.
    h.ack(1, "s2", 1, false);
    h.server.clear();
    assert!(h.server.active_session().unwrap().undelivered.is_empty());
}

#[test]
fn undelivered_texts_can_be_discarded_without_the_composition() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    h.open(1, "s1", "chat");
    h.type_text("long");
    h.key(Key::Enter);
    h.ack(1, "s1", 1, false);
    h.type_text("ab");
    let out = h.server.discard_undelivered();
    assert!(out.messages.is_empty() && out.events.is_empty());
    assert!(h.server.active_session().unwrap().undelivered.is_empty());
    assert_eq!(h.server.active_state().unwrap().preedit.text(), "ab");
    // Nothing is open: nothing happens.
    h.close(1, "s1");
    assert!(h.server.discard_undelivered().events.is_empty());
}

#[test]
fn commit_events_carry_the_field_text_before_the_cursor() {
    let preceding = |out: &Output| -> Vec<String> {
        out.events
            .iter()
            .filter_map(|e| match e {
                HostEvent::Committed { preceding_text, .. } => Some(preceding_text.clone()),
                _ => None,
            })
            .collect()
    };
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s1", "chat");
    open.initial_text = "abc".into();
    h.open_with(1, open);
    h.type_text("de");
    assert_eq!(preceding(&h.key(Key::Enter)), ["abcde"]);
    assert_eq!(h.server.active_session().unwrap().preceding_text, "abcde");
    // A deletion replaces the whole field; the event still reports only
    // what is before the cursor.
    assert_eq!(preceding(&h.key(Key::Backspace)), ["abcd"]);
    assert_eq!(h.server.active_session().unwrap().preceding_text, "abcd");

    // Password text never reaches the overlay's preview.
    let mut open = open_msg("s2", "password");
    open.field_hint = FieldHint::Password;
    h.open_with(1, open);
    assert_eq!(preceding(&h.key('x')), [""]);
    assert_eq!(h.server.active_session().unwrap().preceding_text, "");
    h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s2".into(),
            commit_id: 1,
            accepted: true,
            updated_text: Some("hidden".into()),
            updated_cursor_pos: Some(6),
        }),
    );
    assert_eq!(h.server.active_session().unwrap().preceding_text, "");
}

#[test]
fn a_snapshot_blocked_by_a_pending_replacement_cannot_restore_stale_preview() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s1", "chat");
    open.initial_text = "abcd".into();
    h.open_with(1, open);
    let first = commits(&h.key(Key::Backspace))[0].commit_id;
    let second = commits(&h.key(Key::Backspace))[0].commit_id;
    let third = commits(&h.key(Key::Backspace))[0].commit_id;
    h.ack(1, "s1", first, false);
    for (commit_id, text, expected) in [(second, "ab", ""), (third, "a", "a")] {
        h.send(
            1,
            ClientMessage::CommitAck(CommitAck {
                session_id: "s1".into(),
                commit_id,
                accepted: true,
                updated_text: Some(text.into()),
                updated_cursor_pos: None,
            }),
        );
        assert_eq!(h.server.active_session().unwrap().preceding_text, expected);
    }
}

#[test]
fn retry_keeps_preview_hidden_until_a_fresh_field_report() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    h.open(1, "s1", "chat");
    h.type_text("a");
    h.key(Key::Enter);
    h.clear_log();
    h.ack(1, "s1", 1, false);
    assert_eq!(h.server.active_session().unwrap().preceding_text, "");
    assert!(h.calls().contains(&EngineCall::SetContext {
        session: SessionHandle(1),
        preceding: "a".into(),
        following: String::new(),
    }));

    let retry = h.server.resend_undelivered();
    assert_eq!(commits(&retry)[0].text, "a");
    assert!(matches!(retry.events.as_slice(),
        [HostEvent::Committed { preceding_text, .. }] if preceding_text.is_empty()
    ));
    assert!(h.ack(1, "s1", 2, true).events.is_empty());
    assert_eq!(h.server.active_session().unwrap().preceding_text, "");

    h.type_text("b");
    let out = h.key(Key::Enter);
    assert!(out.events.iter().any(|event| matches!(event,
        HostEvent::Committed { preceding_text, .. } if preceding_text.is_empty()
    )));
    let out = h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: 3,
            accepted: true,
            updated_text: Some("ab".into()),
            updated_cursor_pos: Some(2),
        }),
    );
    assert_eq!(
        out.events,
        vec![HostEvent::ContextUpdated {
            preceding_text: "ab".into()
        }]
    );
}

#[test]
fn commit_ack_emits_context_updated_when_preceding_text_changes() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s1", "chat");
    open.initial_text = "hello ".into();
    h.open_with(1, open);

    // Matching `updated_text` does not emit a redundant ContextUpdated.
    h.type_text("world");
    h.key(Key::Enter);
    let out = h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: 1,
            accepted: true,
            updated_text: Some("hello world".into()),
            updated_cursor_pos: Some(11),
        }),
    );
    assert!(out.events.is_empty());

    // Accepted ack with truncated text and moved cursor emits ContextUpdated.
    h.type_text("!");
    h.key(Key::Enter);
    let out = h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: 2,
            accepted: true,
            updated_text: Some("hello wo!".into()),
            updated_cursor_pos: Some(8),
        }),
    );
    assert_eq!(
        out.events,
        vec![HostEvent::ContextUpdated {
            preceding_text: "hello wo".into(),
        }]
    );

    // Refused ack with `updated_text` emits both ContextUpdated and CommitRefused.
    h.type_text("z");
    h.key(Key::Enter);
    let out = h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: 3,
            accepted: false,
            updated_text: Some("hello wo!".into()),
            updated_cursor_pos: Some(8),
        }),
    );
    assert_eq!(
        out.events,
        vec![
            HostEvent::ContextUpdated {
                preceding_text: "hello wo".into(),
            },
            HostEvent::CommitRefused {
                revision: h.server.active_session().unwrap().retry_revision.clone(),
                index: 0,
                text: "z".into()
            },
        ]
    );

    // A refusal without a snapshot hides the obsolete preview before showing the notice.
    h.type_text("q");
    h.key(Key::Enter); // commit 4
    let out = h.ack(1, "s1", 4, false);
    assert_eq!(
        out.events,
        vec![
            HostEvent::ContextUpdated {
                preceding_text: String::new()
            },
            HostEvent::CommitRefused {
                revision: h.server.active_session().unwrap().retry_revision.clone(),
                index: 1,
                text: "q".into()
            },
        ]
    );

    // Two pending InsertAtCursor commits: acking the first replays the second
    // on top of `updated_text`.
    h.type_text("a");
    h.key(Key::Enter); // commit 5
    h.type_text("b");
    h.key(Key::Enter); // commit 6
    let out = h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: 5,
            accepted: true,
            updated_text: Some("HELLO A!".into()),
            updated_cursor_pos: Some(7),
        }),
    );
    assert_eq!(
        out.events,
        vec![HostEvent::ContextUpdated {
            preceding_text: "HELLO Ab".into(),
        }]
    );
    // Out-of-order: ack commit 7 first with `updated_text`, then ack older
    // commit 6 with conflicting `updated_text`; older ack must be ignored.
    h.type_text("x");
    h.key(Key::Enter); // commit 7
    let out = h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: 7,
            accepted: true,
            updated_text: Some("NEWER".into()),
            updated_cursor_pos: Some(5),
        }),
    );
    assert_eq!(
        out.events,
        vec![HostEvent::ContextUpdated {
            preceding_text: "NEWER".into(),
        }]
    );
    let out = h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: 6,
            accepted: true,
            updated_text: Some("OLDER".into()),
            updated_cursor_pos: Some(5),
        }),
    );
    assert!(out.events.is_empty());
    assert_eq!(h.server.active_session().unwrap().preceding_text, "NEWER");

    // A pending ReplaceAll commit prevents an older ack from overwriting the
    // model or emitting a stale ContextUpdated.
    h.type_text("c");
    h.key(Key::Enter); // commit 8 (InsertAtCursor) -> "NEWERc"
    h.key(Key::Backspace); // commit 9 (ReplaceAll) -> "NEWER"
    let out = h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: 8,
            accepted: true,
            updated_text: Some("STALE".into()),
            updated_cursor_pos: Some(5),
        }),
    );
    assert!(out.events.is_empty());
    assert_eq!(h.server.active_session().unwrap().preceding_text, "NEWER");
    h.ack(1, "s1", 9, true);

    // Password fields never emit ContextUpdated.
    let mut open = open_msg("s2", "password");
    open.field_hint = FieldHint::Password;
    h.open_with(1, open);
    h.key('x');
    let out = h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s2".into(),
            commit_id: 1,
            accepted: true,
            updated_text: Some("hidden".into()),
            updated_cursor_pos: Some(6),
        }),
    );
    assert!(out.events.is_empty());

    // Once a session commits in manual private mode (`private_used == true`),
    // toggling private mode back off still keeps context suppressed for later
    // acks with `updated_text`.
    let mut open = open_msg("s3", "chat");
    open.initial_text = "abc".into();
    h.open_with(1, open);
    h.type_text("d");
    h.key(Key::Enter); // commit 1 (non-private)
    let private = h.server.engine().private_flag();
    private.store(true, std::sync::atomic::Ordering::SeqCst);
    h.type_text("e"); // commit 2 (sets private_used = true, clears preceding)
    let out = h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s3".into(),
            commit_id: 1,
            accepted: true,
            updated_text: Some("secret1".into()),
            updated_cursor_pos: Some(7),
        }),
    );
    assert!(out.events.is_empty());
    private.store(false, std::sync::atomic::Ordering::SeqCst);
    let out = h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s3".into(),
            commit_id: 2,
            accepted: true,
            updated_text: Some("secret2".into()),
            updated_cursor_pos: Some(7),
        }),
    );
    assert!(out.events.is_empty());
    assert_eq!(h.server.active_session().unwrap().preceding_text, "");

    // Turning manual private mode on while preceding_text is still non-empty
    // clears it via ContextUpdated on the next ack.
    let mut open = open_msg("s4", "chat");
    open.initial_text = "abc".into();
    h.open_with(1, open);
    h.type_text("d");
    h.key(Key::Enter); // commit 1
    private.store(true, std::sync::atomic::Ordering::SeqCst);
    let out = h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s4".into(),
            commit_id: 1,
            accepted: true,
            updated_text: Some("secret".into()),
            updated_cursor_pos: Some(6),
        }),
    );
    assert_eq!(
        out.events,
        vec![HostEvent::ContextUpdated {
            preceding_text: String::new(),
        }]
    );
}

#[test]
fn late_acceptance_after_reopening_removes_only_the_matching_retry() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    h.client(2, "other");
    h.open(1, "s1", "chat");
    h.type_text("one");
    h.key(Key::Enter);
    h.type_text("two");
    h.key(Key::Enter);
    h.close(1, "s1");
    h.open(1, "s2", "chat");
    h.ack(2, "s1", 1, true);
    assert_eq!(
        h.server.active_session().unwrap().undelivered,
        ["one", "two"]
    );
    h.ack(1, "s1", 2, false);
    h.ack(1, "s1", 2, true);
    h.ack(1, "s1", 1, true);
    assert_eq!(h.server.active_session().unwrap().undelivered, ["two"]);
    let retry = commits(&h.server.resend_undelivered());
    assert_eq!(retry.len(), 1);
    assert_eq!(retry[0].text, "two");
}

#[test]
fn late_acknowledgements_resolve_kept_commits() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    h.open(1, "s1", "chat");
    h.type_text("hi");
    h.key(Key::Enter);
    // The client closes the field before acknowledging the commit.
    let out = h.close(1, "s1");
    assert!(closed(&out, 1).has_draft);
    assert_eq!(h.server.draft_count(), 1);
    // The acknowledgement arrives afterwards and clears the draft.
    let out = h.ack(1, "s1", 1, true);
    assert!(out.messages.is_empty());
    assert_eq!(h.server.draft_count(), 0);
}

#[test]
fn zero_draft_limit_reports_no_draft_and_releases_the_composition() {
    let mut h = Harness::with(ServerConfig {
        max_drafts: 0,
        ..ServerConfig::default()
    });
    h.client(1, "astarot");
    h.open(1, "s1", "chat");
    h.type_text("draft");
    h.clear_log();
    let out = h.server.dismiss();
    assert_eq!(h.server.draft_count(), 0);
    assert!(!closed(&out, 1).has_draft);
    assert!(out.events.iter().any(|e| matches!(
        e,
        HostEvent::Closed {
            has_draft: false,
            ..
        }
    )));
    assert_eq!(h.calls(), vec![EngineCall::DeleteSession(SessionHandle(1))]);
    assert!(compositions(&h.open(1, "s2", "chat")).is_empty());
}

#[test]
fn drafts_are_limited() {
    let mut h = Harness::with(ServerConfig {
        max_drafts: 1,
        ..ServerConfig::default()
    });
    h.client(1, "astarot");
    h.open(1, "s1", "f1");
    h.type_text("one");
    h.open(1, "s2", "f2");
    h.type_text("two");
    h.server.dismiss();
    assert_eq!(h.server.draft_count(), 1);
    let out = h.open(1, "s3", "f1");
    assert!(compositions(&out).is_empty(), "the older draft was dropped");
}

// ----- field context and password fields ----------------------------------

#[test]
fn text_before_the_cursor_reaches_the_engine() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s1", "chat");
    open.initial_text = "今日は晴れ。明日も".into();
    open.cursor_pos = Some(6);
    h.open_with(1, open);
    let calls = h.calls();
    let session = match calls.first() {
        Some(EngineCall::CreateSession(s)) => *s,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        calls[1],
        EngineCall::SetContext {
            session,
            preceding: "今日は晴れ。".into(),
            following: "明日も".into(),
        }
    );
    assert_eq!(
        h.server.active_session().unwrap().preceding_text,
        "今日は晴れ。"
    );
}

#[test]
fn long_context_is_trimmed_to_the_configured_length() {
    let mut h = Harness::with(ServerConfig {
        context_chars: 4,
        ..ServerConfig::default()
    });
    h.client(1, "astarot");
    let mut open = open_msg("s1", "chat");
    open.initial_text = "0123456789".into();
    open.cursor_pos = Some(5);
    h.open_with(1, open);
    assert!(h.calls().contains(&EngineCall::SetContext {
        session: SessionHandle(1),
        preceding: "1234".into(),
        following: "5678".into(),
    }));
    h.type_text("x");
    h.key(Key::Enter);
    assert_eq!(h.server.active_session().unwrap().preceding_text, "234x");
}

#[test]
fn password_fields_never_reach_the_engine() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    // A draft of the same field from before it became a password field.
    h.open(1, "s0", "login");
    h.type_text("old");
    h.server.dismiss();
    assert_eq!(h.server.draft_count(), 1);
    h.clear_log();

    let mut open = open_msg("s1", "login");
    open.initial_text = "secret-prefix".into();
    open.cursor_pos = Some(6);
    open.field_hint = FieldHint::Password;
    let out = h.open_with(1, open);
    assert!(matches!(only(&out, 1), ServerMessage::KeyboardOpened(_)));
    assert_eq!(h.server.draft_count(), 0, "the old draft is dropped");
    let HostEvent::Opened(info) = &out.events[0] else {
        panic!()
    };
    assert_eq!(info.preceding_text, "");
    // Dropping the old draft deleted its conversion session; nothing else
    // reached the engine.
    let after_open = h.calls();
    assert!(
        after_open
            .iter()
            .all(|c| matches!(c, EngineCall::DeleteSession(_) | EngineCall::Action(..))),
        "{after_open:?}"
    );
    h.clear_log();

    // Keys are committed as raw ASCII, one by one.
    let mut texts = Vec::new();
    for c in ['p', 'A', '5', '!', ' '] {
        let out = h.key(c);
        assert!(compositions(&out).is_empty());
        texts.extend(commits(&out).into_iter().map(|c| c.text));
    }
    assert_eq!(texts, ["p", "A", "5", "!", " "]);
    // Non-ASCII and modified keys are not committed.
    assert_eq!(
        h.key('あ').events,
        vec![HostEvent::KeyUnhandled('あ'.into())]
    );
    let ctrl = KeyStroke {
        key: Key::Char('v'),
        modifiers: Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    };
    assert!(commits(&h.key(ctrl)).is_empty());
    // Conversion actions do nothing.
    assert!(
        h.server
            .action(trimasel_conversion::EngineAction::Convert)
            .messages
            .is_empty()
    );
    // Backspace rewrites the field model, which holds the client's text.
    let out = h.key(Key::Backspace);
    assert_eq!(commits(&out)[0].edit_mode, EditMode::ReplaceAll);

    // A refused password commit is not kept.
    h.ack(1, "s1", 1, false);
    let out = h.key(Key::Enter);
    let k = closed(&out, 1);
    assert_eq!((k.reason, k.has_draft), (CloseReason::Submitted, false));
    assert_eq!(h.server.draft_count(), 0);

    assert!(h.calls().is_empty(), "{:?}", h.calls());
}

#[test]
fn reopened_draft_retries_pending_and_refused_text_in_typing_order() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    for (session, text) in [("s1", "abc"), ("s2", "def"), ("s3", "ghi")] {
        let mut open = open_msg(session, "address");
        open.field_hint = FieldHint::Url;
        h.open_with(1, open);
        h.type_text(text);
        h.ack(1, session, 3, false);
        h.ack(1, session, 2, false);
        h.close(1, session);
    }

    h.open(1, "s4", "address");
    assert_eq!(
        h.server.active_session().unwrap().undelivered.concat(),
        "abcdefghi"
    );
    let out = h.server.resend_undelivered();
    assert_eq!(
        commits(&out)
            .iter()
            .map(|c| c.text.as_str())
            .collect::<String>(),
        "abcdefghi"
    );
}

#[test]
fn ascii_only_and_url_fields_are_typed_directly_but_keep_drafts() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    for (hint, wide_ok, first, second) in [
        (FieldHint::AsciiOnly, false, "ascii", "ascii2"),
        (FieldHint::Url, true, "url", "url2"),
    ] {
        h.clear_log();
        let mut open = open_msg(first, "address");
        open.initial_text = "https://".into();
        open.field_hint = hint;
        let out = h.open_with(1, open);
        let HostEvent::Opened(info) = &out.events[0] else {
            panic!()
        };
        // Not secret: the preview shows the text before the cursor.
        assert_eq!(info.preceding_text, "https://");
        let out = h.key('a');
        assert!(compositions(&out).is_empty());
        assert_eq!(commits(&out)[0].text, "a");
        let out = h.key('ä');
        assert_eq!(!commits(&out).is_empty(), wide_ok, "{hint:?}");
        // A refused commit is kept for this field.
        h.ack(1, first, 1, false);
        let out = h.close(1, first);
        assert!(closed(&out, 1).has_draft);
        assert!(h.calls().is_empty(), "{hint:?}: {:?}", h.calls());
        // Reopening shows the kept text; then clear it.
        let mut open = open_msg(second, "address");
        open.field_hint = hint;
        let out = h.open_with(1, open);
        let HostEvent::Opened(info) = &out.events[0] else {
            panic!()
        };
        // The refused "a", and in a url field also the unacknowledged "ä".
        let expected: &[&str] = if wide_ok { &["a", "ä"] } else { &["a"] };
        assert_eq!(info.undelivered, expected);
        h.server.cancel();
    }
}

#[test]
fn the_field_kind_reaches_the_conversion_boundary_for_converted_fields_only() {
    use trimasel_conversion::FieldHint as Engine;
    let engine = EchoEngine::new();
    let hints = engine.hints();
    let now = Instant::now();
    let mut server = ProtocolServer::new(engine, ServerConfig::default(), now);
    let frame = |m: ClientMessage| m.encode();
    assert!(server.connect(1, now).messages.is_empty());
    server.receive(
        1,
        Ok(&frame(ClientMessage::Hello(Hello {
            client_name: "astarot".into(),
            client_version: None,
            capabilities: vec![],
        }))),
        now,
    );
    for (i, hint) in [
        FieldHint::Chat,
        FieldHint::Search,
        FieldHint::Multiline,
        FieldHint::AsciiPreferred,
        FieldHint::AsciiOnly,
        FieldHint::Url,
        FieldHint::Password,
    ]
    .into_iter()
    .enumerate()
    {
        let mut open = open_msg(&format!("s{i}"), &format!("f{i}"));
        open.field_hint = hint;
        let out = server.receive(1, Ok(&frame(ClientMessage::OpenKeyboard(open))), now);
        // Each open supersedes the field before it.
        assert!(
            out.events.iter().any(|e| matches!(e, HostEvent::Opened(_))),
            "{hint:?}"
        );
    }
    // Direct and private fields have no conversion session, so nothing
    // about them is passed on.
    let seen: Vec<Engine> = hints.lock().unwrap().iter().map(|(_, h)| *h).collect();
    assert_eq!(
        seen,
        [
            Engine::Chat,
            Engine::Search,
            Engine::Multiline,
            Engine::AsciiPreferred
        ]
    );
}

#[test]
fn unicode_field_limits_count_scalars_and_invalid_opens_keep_the_active_session() {
    let mut h = Harness::new();
    h.client(1, &"あ".repeat(128));
    let session = "🦀".repeat(128);
    let mut valid = open_msg(&session, &"名".repeat(256));
    valid.request_id = Some("指".repeat(128));
    valid.purpose = Some("文".repeat(256));
    let opened = h.open_with(1, valid.clone());
    assert!(matches!(
        to(&opened, 1).first(),
        Some(ServerMessage::KeyboardOpened(_))
    ));
    h.type_text("ab");

    let mut long_session = valid.clone();
    long_session.session_id.push('x');
    let mut long_request = valid.clone();
    long_request.request_id.as_mut().unwrap().push('x');
    let mut long_field = valid.clone();
    long_field.field_id.push('x');
    let mut long_purpose = valid;
    long_purpose.purpose.as_mut().unwrap().push('x');
    for open in [long_session, long_request, long_field, long_purpose] {
        let out = h.open_with(1, open);
        assert_eq!(error_of(&only(&out, 1)).code, ErrorCode::InvalidField);
    }
    let out = h.key(Key::Enter);
    let sent = commits(&out);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].session_id, session);
    assert_eq!(sent[0].text, "ab");
}

#[test]
fn manual_private_mode_suppresses_context_preview_and_drafts() {
    use std::sync::atomic::Ordering;

    fn preceding(out: &Output) -> Vec<&str> {
        out.events
            .iter()
            .filter_map(|e| match e {
                HostEvent::Committed { preceding_text, .. } => Some(preceding_text.as_str()),
                _ => None,
            })
            .collect()
    }

    let mut h = Harness::new();
    let private = h.server.engine().private_flag();
    h.client(1, "astarot");

    // Park a non-private refused commit and a composition for field "chat".
    h.open(1, "s0", "chat");
    h.type_text("hi");
    let c = commits(&h.key(Key::Enter))[0].clone();
    h.ack(1, "s0", c.commit_id, false);
    h.type_text("draft");
    h.server.dismiss();
    assert_eq!(h.server.draft_count(), 1);
    h.clear_log();

    // Opening "chat" while manual private mode is on drops the composition,
    // hides initial_text, sends no set_context, and keeps the earlier
    // non-private undelivered text parked until a non-private open.
    private.store(true, Ordering::SeqCst);
    let mut open = open_msg("s1", "chat");
    open.initial_text = "secret0".into();
    let out = h.open_with(1, open);
    let HostEvent::Opened(info) = &out.events[0] else {
        panic!()
    };
    assert_eq!(info.preceding_text, "");
    assert!(info.undelivered.is_empty());
    assert!(compositions(&out).is_empty());
    assert!(
        !h.calls()
            .iter()
            .any(|c| matches!(c, EngineCall::SetContext { .. }))
    );

    // Commits typed in private mode keep preceding_text empty and Backspace
    // still edits the client's field via ReplaceAll.
    let out = h.key('p');
    let p_commit = commits(&out)[0].clone();
    assert_eq!(p_commit.text, "p");
    assert_eq!(preceding(&out), [""]);
    let out = h.key('q');
    assert_eq!(commits(&out)[0].text, "q");
    let out = h.key(Key::Backspace);
    assert_eq!(commits(&out)[0].edit_mode, EditMode::ReplaceAll);
    assert_eq!(preceding(&out), [""]);

    // Closing a private session while earlier non-private undelivered text is
    // still parked reports `has_draft: true` without adding the private commits.
    let out = h.close(1, "s1");
    assert!(closed(&out, 1).has_draft);

    // Reopen in private mode, type private commits, then turn private mode off
    // before acking: a refusal of the private commit still does not become
    // undelivered, and ack with updated_text still does not leak into
    // preceding_text or set_context.
    let mut open = open_msg("s1b", "chat");
    open.initial_text = "secret0".into();
    let _ = h.open_with(1, open);
    let out = h.key('p');
    let p_commit = commits(&out)[0].clone();
    let out = h.key('q');
    assert_eq!(commits(&out)[0].text, "q");

    private.store(false, Ordering::SeqCst);
    let out = h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s1b".into(),
            commit_id: p_commit.commit_id,
            accepted: false,
            updated_text: Some("secret0".into()),
            updated_cursor_pos: Some(7),
        }),
    );
    assert!(
        !out.events
            .iter()
            .any(|e| matches!(e, HostEvent::CommitRefused { .. }))
    );
    assert!(h.server.active_session().unwrap().undelivered.is_empty());
    assert_eq!(h.server.active_session().unwrap().preceding_text, "");

    // Leaving a new non-private commit unacknowledged and closing preserves
    // the earlier non-private "hi" ahead of the new one, and drops private "q".
    h.type_text("ok");
    let _ = h.key(Key::Enter);
    let out = h.close(1, "s1b");
    assert!(closed(&out, 1).has_draft);

    let out = h.open(1, "s2", "chat");
    let HostEvent::Opened(info) = &out.events[0] else {
        panic!()
    };
    assert_eq!(info.undelivered, ["hi", "ok"]);
    assert!(
        !h.calls().iter().any(|c| matches!(
            c,
            EngineCall::SetContext { preceding, following, .. }
                if preceding.contains("secret0") || preceding.contains('p') || following.contains("secret0")
        ))
    );
    h.server.cancel();

    // Direct non-password fields (url, ascii_only) also honor manual private mode.
    for (hint, session) in [(FieldHint::Url, "url"), (FieldHint::AsciiOnly, "ascii")] {
        private.store(true, Ordering::SeqCst);
        let mut open = open_msg(session, "direct");
        open.field_hint = hint;
        open.initial_text = "token".into();
        let out = h.open_with(1, open);
        let HostEvent::Opened(info) = &out.events[0] else {
            panic!()
        };
        assert_eq!(info.preceding_text, "");
        let out = h.key('k');
        let c = commits(&out)[0].clone();
        assert_eq!(preceding(&out), [""]);
        let out = h.ack(1, session, c.commit_id, false);
        assert!(
            !out.events
                .iter()
                .any(|e| matches!(e, HostEvent::CommitRefused { .. }))
        );
        let _ = h.key('m');
        let out = h.close(1, session);
        assert!(!closed(&out, 1).has_draft);
        assert_eq!(h.server.draft_count(), 0);
        private.store(false, Ordering::SeqCst);
    }

    // Turning private on mid-session before an ack or dismiss clears
    // preceding_text, skips set_context, and drops any pending composition.
    h.open(1, "s4", "mid");
    h.type_text("ab");
    let c = commits(&h.key(Key::Enter))[0].clone();
    h.type_text("comp");
    h.clear_log();
    private.store(true, Ordering::SeqCst);
    h.send(
        1,
        ClientMessage::CommitAck(CommitAck {
            session_id: "s4".into(),
            commit_id: c.commit_id,
            accepted: true,
            updated_text: Some("ab".into()),
            updated_cursor_pos: Some(2),
        }),
    );
    assert_eq!(h.server.active_session().unwrap().preceding_text, "");
    assert!(
        !h.calls()
            .iter()
            .any(|c| matches!(c, EngineCall::SetContext { .. }))
    );
    let out = h.server.dismiss();
    assert!(!closed(&out, 1).has_draft);
    assert_eq!(h.server.draft_count(), 0);
}

fn snapshot(commit_id: u64, text: &str, cursor: u32) -> ClientMessage {
    ClientMessage::CommitAck(CommitAck {
        session_id: "s1".into(),
        commit_id,
        accepted: true,
        updated_text: Some(text.into()),
        updated_cursor_pos: Some(cursor),
    })
}

#[test]
fn late_snapshot_after_a_textless_acceptance_blocks_rewrites_until_resynced() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s1", "code");
    open.field_hint = FieldHint::AsciiOnly;
    open.initial_text = "Z".into();
    open.cursor_pos = Some(0);
    h.open_with(1, open);
    let first = commits(&h.key('a'))[0].commit_id;
    let second = commits(&h.key('b'))[0].commit_id;
    h.ack(1, "s1", second, true);
    assert_eq!(h.server.active_session().unwrap().preceding_text, "ab");

    let out = h.send(1, snapshot(first, "aZ", 1));
    assert_eq!(
        out.events,
        [HostEvent::ContextUpdated {
            preceding_text: String::new()
        }]
    );
    assert_eq!(h.server.active_session().unwrap().preceding_text, "");
    for key in [Key::Backspace, Key::Delete] {
        let out = h.key(key);
        assert!(commits(&out).is_empty());
        assert!(out.events.contains(&HostEvent::KeyUnhandled(key.into())));
    }

    let out = h.key('c');
    let third = &commits(&out)[0];
    assert_eq!(third.text, "c");
    assert_eq!(h.server.active_session().unwrap().preceding_text, "");
    let out = h.send(1, snapshot(third.commit_id, "abcZ", 3));
    assert_eq!(
        out.events,
        [HostEvent::ContextUpdated {
            preceding_text: "abc".into()
        }]
    );
    let edit = commits(&h.key(Key::Backspace)).remove(0);
    assert_eq!(edit.edit_mode, EditMode::ReplaceAll);
    assert_eq!(edit.text, "abZ");
    assert_eq!(edit.cursor_pos, Some(2));
}

#[test]
fn a_textless_ack_for_an_empty_replacement_but_not_submit_supersedes_older_text() {
    for key in [Key::Backspace, Key::Enter] {
        let mut h = Harness::with(ServerConfig {
            close_on_submit: false,
            ..ServerConfig::default()
        });
        h.client(1, "astarot");
        let mut open = open_msg("s1", "code");
        open.field_hint = FieldHint::AsciiOnly;
        h.open_with(1, open);
        let first = commits(&h.key('a'))[0].commit_id;
        let second = commits(&h.key(key)).remove(0);
        assert!(second.text.is_empty());
        assert_eq!(second.submit_field, key == Key::Enter);
        h.ack(1, "s1", second.commit_id, true);
        h.send(1, snapshot(first, "A", 1));
        let expected = if key == Key::Enter { "A" } else { "" };
        assert_eq!(h.server.active_session().unwrap().preceding_text, expected);
    }
}

#[test]
fn textless_acceptances_keep_the_highest_edit_id_across_reordered_acks() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s1", "code");
    open.field_hint = FieldHint::AsciiOnly;
    h.open_with(1, open);
    let [first, second, third] = ['a', 'b', 'c'].map(|ch| commits(&h.key(ch))[0].commit_id);
    h.ack(1, "s1", third, true);
    h.ack(1, "s1", first, true);
    h.send(1, snapshot(second, "ab", 2));
    assert_eq!(h.server.active_session().unwrap().preceding_text, "");
    assert!(commits(&h.key(Key::Backspace)).is_empty());
}

#[test]
fn late_snapshot_after_textless_acceptance_does_not_rewind_conversion_context() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("s1", "chat");
    open.initial_text = "前後".into();
    open.cursor_pos = Some(1);
    h.open_with(1, open);
    h.type_text("a");
    let first = commits(&h.key(Key::Enter))[0].commit_id;
    h.type_text("b");
    let second = commits(&h.key(Key::Enter))[0].commit_id;
    h.ack(1, "s1", second, true);

    h.clear_log();
    h.send(1, snapshot(first, "前a後", 2));
    assert_eq!(h.server.active_session().unwrap().preceding_text, "");
    assert_eq!(
        h.calls(),
        [EngineCall::SetContext {
            session: SessionHandle(1),
            preceding: "前ab".into(),
            following: "後".into(),
        }]
    );
}

#[test]
fn late_ack_after_reopen_does_not_replace_the_new_field() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    h.open(1, "s1", "chat");
    h.type_text("old");
    let old = commits(&h.key(Key::Enter)).remove(0);
    h.close(1, "s1");
    let rejected = h.open(1, "s1", "chat");
    assert_eq!(error_of(&only(&rejected, 1)).code, ErrorCode::InvalidField);
    assert!(h.server.active_session().is_none());
    let mut open = open_msg("s2", "chat");
    open.initial_text = "new".into();
    h.open_with(1, open);
    h.type_text("x");
    let new = commits(&h.key(Key::Enter)).remove(0);
    let out = h.send(1, snapshot(old.commit_id, "old", 3));
    let info = h.server.active_session().unwrap();
    let preview = info.preceding_text.clone();
    let waiting = info.undelivered.clone();
    let edits = commits(&h.key(Key::Backspace));
    let replacement = edits.first().map(|edit| edit.text.as_str());
    assert_eq!(old.commit_id, new.commit_id);
    assert!(matches!(
        out.events.as_slice(),
        [HostEvent::RestoredCommitAccepted { index: 0, .. }]
    ));
    assert_eq!(preview, "newx");
    assert!(waiting.is_empty());
    assert_eq!(replacement, Some("new"));
}

#[test]
fn late_ack_on_another_connection_resolves_only_its_own_draft() {
    let mut h = Harness::new();
    for (conn, field) in [(1, "left"), (2, "right")] {
        h.client(conn, "astarot");
        h.open(conn, "s1", field);
        h.type_text(field);
        assert_eq!(commits(&h.key(Key::Enter))[0].commit_id, 1);
        h.close(conn, "s1");
    }
    h.open(1, "s2", "left");
    let out = h.ack(2, "s1", 1, true);
    let left = h.server.active_session().unwrap().undelivered.clone();
    h.close(1, "s2");
    h.open(2, "s3", "right");
    let right = h.server.active_session().unwrap().undelivered.clone();
    assert!(out.events.is_empty());
    assert_eq!(left, ["left"]);
    assert!(right.is_empty());
}

#[test]
fn duplicate_open_preserves_the_active_session_even_after_many_opens() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let invalid = h.open(1, "s0", "");
    assert_eq!(error_of(&only(&invalid, 1)).code, ErrorCode::InvalidField);
    for i in 0..=20 {
        h.open(1, &format!("s{i}"), "chat");
        assert_eq!(
            h.server.active_session().unwrap().session_id,
            format!("s{i}")
        );
    }
    h.type_text("keep");
    for id in ["s20", "s0"] {
        let mut open = open_msg(id, "other");
        open.request_id = Some("retry".into());
        let out = h.open_with(1, open);
        assert!(out.events.is_empty());
        let reply = only(&out, 1);
        let error = error_of(&reply);
        assert_eq!(error.code, ErrorCode::InvalidField);
        assert!(error.recoverable);
        assert_eq!(error.session_id.as_deref(), Some(id));
        assert_eq!(error.request_id.as_deref(), Some("retry"));
    }
    let commit = commits(&h.key(Key::Enter)).remove(0);
    assert_eq!(commit.session_id, "s20");
    assert_eq!(commit.text, "keep");
}

#[test]
fn reconnect_can_restore_a_draft_but_cannot_ack_the_previous_connections_commit() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    h.open(1, "s1", "chat");
    h.type_text("before");
    h.key(Key::Enter);
    h.server.disconnect(1);
    h.client(1, "astarot");
    h.open(1, "s1", "other");
    h.close(1, "s1");
    h.ack(1, "s1", 1, true);
    h.open(1, "s2", "chat");
    assert_eq!(h.server.active_session().unwrap().undelivered, ["before"]);
}

#[test]
fn original_connection_can_ack_a_draft_restored_on_another_connection() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    h.client(2, "astarot");
    h.open(1, "s1", "chat");
    h.type_text("old");
    h.key(Key::Enter);
    h.open(2, "s1", "chat");
    assert_eq!(h.server.active_session().unwrap().undelivered, ["old"]);
    let out = h.ack(1, "s1", 1, true);
    assert!(matches!(
        out.events.as_slice(),
        [HostEvent::RestoredCommitAccepted { index: 0, .. }]
    ));
    assert!(h.server.active_session().unwrap().undelivered.is_empty());
}

#[test]
fn active_retries_keep_restored_text_first_then_follow_typing_order() {
    let mut h = Harness::new();
    h.client(1, "astarot");
    let mut open = open_msg("old", "chat");
    open.field_hint = FieldHint::AsciiOnly;
    h.open_with(1, open);
    h.type_text("xy");
    h.close(1, "old");
    let mut open = open_msg("new", "chat");
    open.field_hint = FieldHint::AsciiOnly;
    h.open_with(1, open);
    h.type_text("abcd");
    h.ack(1, "new", 4, false);
    h.ack(1, "new", 1, false);
    h.ack(1, "old", 1, true);
    h.ack(1, "new", 3, false);
    let waiting = h.server.active_session().unwrap().undelivered.concat();
    let retry = commits(&h.server.resend_undelivered())
        .into_iter()
        .map(|c| c.text)
        .collect::<String>();
    assert_eq!((waiting.as_str(), retry.as_str()), ("yacd", "yacd"));
}

#[test]
fn late_ack_distinguishes_identical_commits_across_repeated_draft_restores() {
    for parked in [false, true] {
        let mut h = Harness::new();
        // Different connections may legitimately reuse both IDs. The separator
        // makes removal of the wrong "x" observable in the resend order.
        for (conn, text) in [(1, "xy"), (2, "x")] {
            h.client(conn, "astarot");
            let mut open = open_msg("same", "chat");
            open.field_hint = FieldHint::AsciiOnly;
            h.open_with(conn, open);
            let sent = h.type_text(text);
            let first = commits(&sent[0]);
            assert_eq!((first[0].commit_id, first[0].text.as_str()), (1, "x"));
            assert!(closed(&h.close(conn, "same"), conn).has_draft);
        }
        h.client(3, "astarot");
        if parked {
            h.ack(2, "same", 1, true);
            h.open(3, "restored", "chat");
        } else {
            h.open(3, "restored", "chat");
            let field = h.server.active_session().unwrap();
            assert_eq!(field.undelivered, ["x", "y", "x"]);
            let before = field.retry_revision.clone();
            let accepted = h.ack(2, "same", 1, true);
            let field = h.server.active_session().unwrap();
            assert_ne!(field.retry_revision, before);
            assert!(matches!(
                accepted.events.as_slice(),
                [HostEvent::RestoredCommitAccepted { index: 2, revision }]
                    if revision == &field.retry_revision
            ));
        }

        // Repeating the acceptance cannot consume the other connection's entry.
        assert!(h.ack(2, "same", 1, true).events.is_empty());
        assert_eq!(h.server.active_session().unwrap().undelivered, ["x", "y"]);
        let retry = commits(&h.server.resend_undelivered());
        assert_eq!(
            retry.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(),
            ["x", "y"]
        );
        for c in retry {
            assert_eq!(c.session_id, "restored");
            h.ack(3, "restored", c.commit_id, true);
        }
        assert!(!closed(&h.close(3, "restored"), 3).has_draft);
    }
}
