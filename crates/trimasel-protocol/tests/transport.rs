//! End-to-end tests over the platform endpoint: the threaded runtime, the
//! framing, and a real connection (a Unix domain socket here, the
//! current-user Named Pipe on Windows).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use trimasel_conversion::{Key, KeyStroke};
use trimasel_protocol::local::{self, LocalStream};
use trimasel_protocol::message::*;
use trimasel_protocol::testing::EchoEngine;
use trimasel_protocol::{
    HostEvent, Incoming, ProtocolClient, ProtocolServer, RecvError, ServerConfig, ServerRuntime,
};

const WAIT: Duration = Duration::from_secs(5);

fn endpoint() -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\trimasel-test-{}-{n}", std::process::id())
    }
    #[cfg(unix)]
    {
        // Both ends run in this process. The Cargo target path alone can
        // exceed the Unix socket address limit.
        std::env::temp_dir()
            .join(format!("trimasel-ipc-{}-{n}.sock", std::process::id()))
            .to_str()
            .unwrap()
            .to_owned()
    }
}

fn start(config: ServerConfig) -> (ServerRuntime, Receiver<HostEvent>) {
    let listener = local::bind(&endpoint()).unwrap();
    let server = ProtocolServer::new(EchoEngine::new(), config, Instant::now());
    ServerRuntime::start(listener, server)
}

fn connect(rt: &ServerRuntime, auto_pong: bool) -> ProtocolClient<LocalStream> {
    let stream = local::connect(rt.endpoint(), WAIT).unwrap();
    ProtocolClient::new(stream, auto_pong).unwrap()
}

fn hello(client: &ProtocolClient<LocalStream>, name: &str) {
    client
        .send(&ClientMessage::Hello(Hello {
            client_name: name.into(),
            client_version: Some("1.0".into()),
            capabilities: vec![],
        }))
        .unwrap();
    match client.recv(WAIT).unwrap() {
        ServerMessage::Welcome(w) => assert_eq!(w.protocol_version, 1),
        other => panic!("{other:?}"),
    }
}

fn open(client: &ProtocolClient<LocalStream>, session: &str, text: &str) {
    client
        .send(&ClientMessage::OpenKeyboard(OpenKeyboard {
            session_id: session.into(),
            request_id: None,
            field_id: "chat".into(),
            initial_text: text.into(),
            cursor_pos: None,
            selection_end: None,
            field_hint: FieldHint::Chat,
            purpose: Some("Chat".into()),
            max_length: Some(144),
            anchor_pose: None,
        }))
        .unwrap();
    match client.recv_skipping_pings(WAIT).unwrap() {
        ServerMessage::KeyboardOpened(k) => assert_eq!(k.session_id, session),
        other => panic!("{other:?}"),
    }
}

fn wait_event(events: &Receiver<HostEvent>, pred: impl Fn(&HostEvent) -> bool) -> HostEvent {
    let deadline = Instant::now() + WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let e = events
            .recv_timeout(left)
            .expect("expected host event did not arrive");
        if pred(&e) {
            return e;
        }
    }
}

#[test]
fn an_early_open_echoes_both_ids_and_can_be_retried_after_hello() {
    let (rt, _events) = start(ServerConfig::default());
    let client = connect(&rt, true);
    let frame = r#"{"v":1,"type":"open_keyboard","session_id":"s1","request_id":"要求-42","field_id":"chat"}"#;
    client.send_frame(frame).unwrap();
    let ServerMessage::Error(error) = client.recv(WAIT).unwrap() else {
        panic!("expected a handshake error");
    };
    assert_eq!(error.code, ErrorCode::HandshakeRequired);
    assert_eq!(error.session_id.as_deref(), Some("s1"));
    assert_eq!(error.request_id.as_deref(), Some("要求-42"));

    hello(&client, "astarot-test");
    client.send_frame(frame).unwrap();
    let ServerMessage::KeyboardOpened(opened) = client.recv(WAIT).unwrap() else {
        panic!("expected the keyboard to open");
    };
    assert_eq!(opened.session_id, "s1");
    assert_eq!(opened.request_id, error.request_id);
    rt.stop();
}

#[test]
fn full_flow_over_the_local_endpoint() {
    let (rt, events) = start(ServerConfig::default());
    let host = rt.host();
    let client = connect(&rt, true);
    hello(&client, "astarot-test");
    open(&client, "s1", "こんにちは。");
    let HostEvent::Opened(info) = wait_event(&events, |e| matches!(e, HostEvent::Opened(_))) else {
        unreachable!()
    };
    assert_eq!(info.preceding_text, "こんにちは。");
    assert_eq!(info.max_length, Some(144));

    for c in "ok".chars() {
        host.key(c.into());
    }
    let mut last = None;
    while last.as_ref().is_none_or(|p: &String| p != "ok") {
        match client.recv(WAIT).unwrap() {
            ServerMessage::CompositionUpdate(c) => last = Some(c.preedit),
            other => panic!("{other:?}"),
        }
    }
    host.key(Key::Enter.into());
    let commit = match client.recv(WAIT).unwrap() {
        ServerMessage::Commit(c) => c,
        other => panic!("{other:?}"),
    };
    assert_eq!((commit.text.as_str(), commit.commit_id), ("ok", 1));
    assert!(matches!(
        client.recv(WAIT).unwrap(),
        ServerMessage::CompositionUpdate(c) if c.preedit.is_empty()
    ));
    client
        .send(&ClientMessage::CommitAck(CommitAck {
            session_id: "s1".into(),
            commit_id: 1,
            accepted: true,
            updated_text: Some("こんにちは。ok".into()),
            updated_cursor_pos: Some(8),
        }))
        .unwrap();
    client
        .send(&ClientMessage::CloseKeyboard(CloseKeyboard {
            session_id: "s1".into(),
            reason: CloseRequestReason::FieldClosed,
        }))
        .unwrap();
    assert_eq!(
        client.recv(WAIT).unwrap(),
        ServerMessage::KeyboardClosed(KeyboardClosed {
            session_id: "s1".into(),
            reason: CloseReason::ClientClosed,
            has_draft: false,
        })
    );
    wait_event(&events, |e| matches!(e, HostEvent::Closed { .. }));
    rt.stop();
}

#[test]
fn client_checks_frame_bytes_before_sending() {
    use trimasel_protocol::frame::MAX_FRAME_BYTES;

    let (rt, _events) = start(ServerConfig::default());
    let client = connect(&rt, true);
    hello(&client, "astarot-test");
    let ping = r#"{"v":1,"type":"ping","ts_ms":9,"extra":"あ"}"#;
    let limit = format!("{ping}{}", " ".repeat(MAX_FRAME_BYTES - ping.len()));
    let oversized = format!("{limit} ");
    for result in [
        client.send_frame(&oversized),
        client.sender().send_frame(&format!("{oversized}\r")),
    ] {
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
    }
    for ending in ["", "\r"] {
        client.send_frame(&format!("{limit}{ending}")).unwrap();
        assert_eq!(
            client.recv(WAIT).unwrap(),
            ServerMessage::Pong(Ping { ts_ms: 9 })
        );
    }
    rt.stop();
}

#[test]
fn malformed_frames_on_the_wire_are_rejected() {
    let (rt, _events) = start(ServerConfig::default());
    let client = connect(&rt, true);
    hello(&client, "astarot-test");
    for result in [
        client.send_frame(""),
        client.sender().send_frame(" \t\r"),
        client.send_frame("{}\n{}"),
        client.sender().send_frame("{}\r\n"),
    ] {
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
    }
    client.send_bytes(b"\xff\xfe not utf-8\n").unwrap();
    client.send_frame("{ not json").unwrap();
    let mut huge = vec![b'x'; trimasel_protocol::frame::MAX_FRAME_BYTES + 10];
    huge.push(b'\n');
    client.send_bytes(&huge).unwrap();
    client
        .send(&ClientMessage::Ping(Ping { ts_ms: 9 }))
        .unwrap();
    let codes: Vec<ErrorCode> = (0..3)
        .map(|_| match client.recv(WAIT).unwrap() {
            ServerMessage::Error(e) => {
                assert!(e.recoverable);
                e.code
            }
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        codes,
        [
            ErrorCode::InvalidMessage,
            ErrorCode::InvalidMessage,
            ErrorCode::FrameTooLarge
        ]
    );
    assert_eq!(
        client.recv(WAIT).unwrap(),
        ServerMessage::Pong(Ping { ts_ms: 9 })
    );
    rt.stop();
}

#[test]
fn unsupported_version_closes_the_connection() {
    let (rt, _events) = start(ServerConfig::default());
    let client = connect(&rt, true);
    client
        .send_frame(r#"{"v":2,"type":"hello","client_name":"future"}"#)
        .unwrap();
    match client.recv(WAIT).unwrap() {
        ServerMessage::Error(e) => {
            assert_eq!(e.code, ErrorCode::UnsupportedVersion);
            assert!(!e.recoverable);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(client.recv(WAIT), Err(RecvError::Closed));
    rt.stop();
}

#[test]
fn abrupt_disconnect_recovers_and_another_client_takes_over() {
    let (rt, events) = start(ServerConfig::default());
    let host = rt.host();
    let first = connect(&rt, true);
    hello(&first, "astarot-test");
    open(&first, "s1", "");
    host.key('a'.into());
    assert!(matches!(
        first.recv(WAIT).unwrap(),
        ServerMessage::CompositionUpdate(_)
    ));
    // The client process dies without close_keyboard.
    drop(first);
    let closed = wait_event(&events, |e| matches!(e, HostEvent::Closed { .. }));
    assert_eq!(
        closed,
        HostEvent::Closed {
            session_id: "s1".into(),
            reason: CloseReason::ClientClosed,
            has_draft: true,
        }
    );

    // A new connection (the client restarted) gets the draft back.
    let second = connect(&rt, true);
    hello(&second, "astarot-test");
    open(&second, "s2", "");
    match second.recv(WAIT).unwrap() {
        ServerMessage::CompositionUpdate(c) => assert_eq!(c.preedit, "a"),
        other => panic!("{other:?}"),
    }
    host.key(KeyStroke::from(Key::Enter));
    match second.recv(WAIT).unwrap() {
        ServerMessage::Commit(c) => {
            assert_eq!((c.session_id.as_str(), c.text.as_str()), ("s2", "a"))
        }
        other => panic!("{other:?}"),
    }
    rt.stop();
}

#[test]
fn a_second_client_supersedes_the_first() {
    let (rt, _events) = start(ServerConfig::default());
    let a = connect(&rt, true);
    let b = connect(&rt, true);
    hello(&a, "app-a");
    hello(&b, "app-b");
    open(&a, "a1", "");
    open(&b, "b1", "");
    assert_eq!(
        a.recv(WAIT).unwrap(),
        ServerMessage::KeyboardClosed(KeyboardClosed {
            session_id: "a1".into(),
            reason: CloseReason::Superseded,
            has_draft: false,
        })
    );
    rt.stop();
}

#[test]
fn silent_clients_are_pinged_and_dead_ones_dropped() {
    let config = ServerConfig {
        ping_interval: Duration::from_millis(100),
        peer_timeout: Duration::from_millis(400),
        ..ServerConfig::default()
    };
    let (rt, _events) = start(config);
    let alive = connect(&rt, true);
    let dead = connect(&rt, false);
    hello(&alive, "alive");
    hello(&dead, "dead");
    // The client that never answers is pinged, then disconnected.
    assert!(matches!(dead.recv(WAIT).unwrap(), ServerMessage::Ping(_)));
    assert_eq!(dead.recv(WAIT), Err(RecvError::Closed));
    // The answering client stays connected through several ping rounds.
    std::thread::sleep(Duration::from_millis(900));
    alive.send(&ClientMessage::Ping(Ping { ts_ms: 1 })).unwrap();
    assert_eq!(
        alive.recv_skipping_pings(WAIT).unwrap(),
        ServerMessage::Pong(Ping { ts_ms: 1 })
    );
    rt.stop();
}

#[test]
fn errors_for_full_size_requests_fit_in_one_frame() {
    use trimasel_protocol::frame::MAX_FRAME_BYTES;

    let (rt, _events) = start(ServerConfig::default());
    let client = connect(&rt, true);
    hello(&client, "test");
    for (template, code, session, request) in [
        (
            r#"{"v":1,"type":"X","request_id":"r"}"#,
            ErrorCode::InvalidMessage,
            None,
            Some("r"),
        ),
        (
            r#"{"v":1,"type":"open_keyboard","field_id":"f","session_id":"X","request_id":"r"}"#,
            ErrorCode::InvalidField,
            None,
            Some("r"),
        ),
        (
            r#"{"v":1,"type":"open_keyboard","field_id":"f","session_id":"s","request_id":"X"}"#,
            ErrorCode::InvalidField,
            Some("s"),
            None,
        ),
    ] {
        let frame = template.replace('X', &"x".repeat(MAX_FRAME_BYTES - template.len() + 1));
        client.send_frame(&frame).unwrap();
        let ServerMessage::Error(error) = client.recv(WAIT).unwrap() else {
            panic!("expected an error");
        };
        assert_eq!(error.code, code);
        assert!(error.recoverable);
        assert_eq!(error.request_id.as_deref(), request);
        assert_eq!(error.session_id.as_deref(), session);
    }
    client
        .send(&ClientMessage::Ping(Ping { ts_ms: 7 }))
        .unwrap();
    assert_eq!(
        client.recv(WAIT).unwrap(),
        ServerMessage::Pong(Ping { ts_ms: 7 })
    );
    rt.stop();
}

#[test]
fn stopping_the_server_closes_the_session_and_connections() {
    let (rt, _events) = start(ServerConfig::default());
    let client = connect(&rt, true);
    hello(&client, "astarot-test");
    open(&client, "s1", "");
    rt.host().key('a'.into());
    assert!(matches!(
        client.recv(WAIT).unwrap(),
        ServerMessage::CompositionUpdate(_)
    ));
    let endpoint = rt.endpoint().to_owned();
    rt.stop();
    assert!(matches!(
        client.recv(WAIT).unwrap(),
        ServerMessage::KeyboardClosed(KeyboardClosed {
            reason: CloseReason::UserDismissed,
            has_draft: false,
            ..
        })
    ));
    assert!(matches!(client.next(WAIT), Some(Incoming::Closed)));
    assert_eq!(
        client.recv_skipping_pings(Duration::MAX),
        Err(RecvError::Closed)
    );
    drop(client);
    // The endpoint is free again once the server's handles are closed.
    let deadline = Instant::now() + WAIT;
    loop {
        match local::bind(&endpoint) {
            Ok(l) => break drop(l),
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => panic!("endpoint not released: {e}"),
        }
    }
}

#[test]
fn late_acceptance_after_reopen_retries_only_the_refused_commit() {
    let (rt, _events) = start(ServerConfig::default());
    let host = rt.host();
    let client = connect(&rt, true);
    hello(&client, "astarot-test");
    let next = || loop {
        match client.recv_skipping_pings(WAIT).unwrap() {
            ServerMessage::CompositionUpdate(_) => continue,
            msg => break msg,
        }
    };
    let type_word = |ch: char| {
        assert!(host.key(ch.into()));
        assert!(host.key(Key::Enter.into()));
        let ServerMessage::Commit(commit) = next() else {
            panic!("expected a commit");
        };
        assert_eq!(commit.text, ch.to_string());
        commit
    };
    let reply = |commit: &Commit, accepted, text: &str| {
        client
            .send(&ClientMessage::CommitAck(CommitAck {
                session_id: commit.session_id.clone(),
                commit_id: commit.commit_id,
                accepted,
                updated_text: Some(text.into()),
                updated_cursor_pos: Some(text.chars().count() as u32),
            }))
            .unwrap();
    };

    open(&client, "first", "");
    let old = type_word('雨');
    assert!(host.dismiss());
    assert!(matches!(next(), ServerMessage::KeyboardClosed(k) if k.has_draft));

    open(&client, "second", "雨");
    let new = type_word('傘');
    assert_eq!(old.commit_id, new.commit_id);
    reply(&new, false, "雨");
    reply(&old, true, "雨");
    // Order the host retry after both replies without a timing assumption.
    client
        .send(&ClientMessage::Ping(Ping { ts_ms: 17 }))
        .unwrap();
    assert!(matches!(next(), ServerMessage::Pong(Ping { ts_ms: 17 })));
    assert!(host.resend_undelivered());
    let ServerMessage::Commit(retry) = next() else {
        panic!("expected a retry");
    };
    assert_eq!(retry.session_id, "second");
    assert_eq!(retry.commit_id, new.commit_id + 1);
    assert_eq!(retry.text, "傘");
    assert_eq!(retry.edit_mode, EditMode::InsertAtCursor);
    reply(&retry, true, "雨傘");
    // Closing bounds the output stream: no extra commit or pending draft.
    client
        .send(&ClientMessage::CloseKeyboard(CloseKeyboard {
            session_id: "second".into(),
            reason: CloseRequestReason::FieldClosed,
        }))
        .unwrap();
    assert!(
        matches!(next(), ServerMessage::KeyboardClosed(k) if !k.has_draft && k.session_id == "second")
    );
    rt.stop();
}

#[test]
fn backspace_uses_the_acknowledged_scalar_cursor_and_preserves_the_suffix() {
    let (rt, _events) = start(ServerConfig::default());
    let host = rt.host();
    let client = connect(&rt, true);
    hello(&client, "astarot-test");
    open(&client, "unicode", "前😀");
    let next_commit = || loop {
        match client.recv_skipping_pings(WAIT).unwrap() {
            ServerMessage::CompositionUpdate(_) => continue,
            ServerMessage::Commit(c) => break c,
            other => panic!("expected a commit, got {other:?}"),
        }
    };

    assert!(host.key('𠮷'.into()));
    assert!(host.key(Key::Enter.into()));
    let first = next_commit();
    assert_eq!(first.text, "𠮷");
    // The host application also added a suffix. The cursor is after
    // three scalars (five UTF-16 units), just before that suffix.
    client
        .send(&ClientMessage::CommitAck(CommitAck {
            session_id: first.session_id,
            commit_id: first.commit_id,
            accepted: true,
            updated_text: Some("前😀𠮷後".into()),
            updated_cursor_pos: Some(3),
        }))
        .unwrap();
    // Only the suffix changed, so there need not be a context event.
    client
        .send(&ClientMessage::Ping(Ping { ts_ms: 23 }))
        .unwrap();
    assert!(
        matches!(client.recv_skipping_pings(WAIT).unwrap(), ServerMessage::CompositionUpdate(c) if c.preedit.is_empty())
    );
    assert!(matches!(
        client.recv_skipping_pings(WAIT).unwrap(),
        ServerMessage::Pong(Ping { ts_ms: 23 })
    ));
    assert!(host.key(Key::Backspace.into()));
    let edit = next_commit();
    assert_eq!(edit.session_id, "unicode");
    assert_eq!(edit.edit_mode, EditMode::ReplaceAll);
    assert_eq!(edit.text, "前😀後");
    assert_eq!(edit.cursor_pos, Some(2));
    rt.stop();
}

#[test]
fn refusing_the_same_text_again_requires_the_new_notice() {
    use trimasel_protocol::HostCommand;

    const TEXT: &str = "月🌙";
    for resend in [false, true] {
        let (rt, events) = start(ServerConfig::default());
        let host = rt.host();
        let client = connect(&rt, true);
        hello(&client, "astarot-test");
        open(&client, "repeat", "");

        let next = || client.recv_skipping_pings(WAIT).unwrap();
        let expect_commit = |id| {
            assert_eq!(
                next(),
                ServerMessage::Commit(Commit {
                    session_id: "repeat".into(),
                    commit_id: id,
                    text: TEXT.into(),
                    edit_mode: EditMode::InsertAtCursor,
                    submit_field: false,
                    cursor_pos: None,
                })
            );
        };
        let refuse = |id| {
            expect_commit(id);
            client
                .send(&ClientMessage::CommitAck(CommitAck {
                    session_id: "repeat".into(),
                    commit_id: id,
                    accepted: false,
                    updated_text: Some(String::new()),
                    updated_cursor_pos: Some(0),
                }))
                .unwrap();
            let HostEvent::CommitRefused {
                index,
                text,
                revision,
            } = wait_event(&events, |e| matches!(e, HostEvent::CommitRefused { .. }))
            else {
                unreachable!()
            };
            assert_eq!(index, 0);
            assert_eq!(text, TEXT);
            revision
        };

        let answer = |revision, resend| {
            assert!(host.send(HostCommand::AnswerNotice { revision, resend }));
        };

        assert!(host.send(HostCommand::InsertLiteral(TEXT)));
        let first = refuse(1);
        answer(first.clone(), true);
        let second = refuse(2);

        // The field, text and list index are identical. Queue opposite choices
        // so that acting on the old notice changes what reaches the client.
        answer(first, !resend);
        answer(second, resend);

        // Dismiss bounds the stream without a sleep. Only a fresh resend
        // produces an unacknowledged commit and therefore keeps a draft.
        assert!(host.dismiss());
        if resend {
            expect_commit(3);
        }
        assert_eq!(
            next(),
            ServerMessage::KeyboardClosed(KeyboardClosed {
                session_id: "repeat".into(),
                reason: CloseReason::UserDismissed,
                has_draft: resend,
            })
        );
        let notice_or_close = || {
            wait_event(&events, |e| {
                matches!(e, HostEvent::RetryListCleared | HostEvent::Closed { .. })
            })
        };
        assert_eq!(notice_or_close(), HostEvent::RetryListCleared);
        assert!(matches!(notice_or_close(), HostEvent::Closed { .. }));

        open(&client, "reopened", "");
        let HostEvent::Opened(info) = wait_event(&events, |e| matches!(e, HostEvent::Opened(_)))
        else {
            unreachable!()
        };
        if resend {
            assert_eq!(info.undelivered, [TEXT]);
        } else {
            assert!(info.undelivered.is_empty());
        }
        rt.stop();
    }
}
