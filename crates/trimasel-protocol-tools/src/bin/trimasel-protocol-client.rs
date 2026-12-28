//! Standalone test client for TRIMASEL's local protocol.
//!
//! It plays the part of a thin receiver (such as ASTAROT's) so the protocol
//! can be checked without ASTAROT. See `--help`.

use std::io::BufRead;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use trimasel_protocol::field::FieldText;
use trimasel_protocol::local::{self, LocalStream};
use trimasel_protocol::message::*;
use trimasel_protocol::{Incoming, ProtocolClient, RecvError};
use trimasel_protocol_tools::Args;

const HELP: &str = "\
trimasel-protocol-client: test client for TRIMASEL's local protocol

Usage: trimasel-protocol-client <demo|ping|repl> [options]

Commands:
  demo   Open one keyboard session: hello, open_keyboard, print composition
         updates, apply and acknowledge commits, then close_keyboard after
         --close-after commits (or wait until TRIMASEL closes the session).
         Type on TRIMASEL's keyboard (or the headless host) meanwhile.
  ping   Send hello and ping, and print the round trip time.
  repl   Send each JSON line typed here as one frame and print every
         message received.

Options:
  --endpoint <name>   Endpoint to connect to (default: your user's endpoint)
  --name <name>       client_name in hello (default: trimasel-protocol-client)
  --field <id>        field_id (default: demo-field)
  --text <text>       initial_text of the field
  --cursor <n>        cursor_pos in initial_text (default: end)
  --hint <hint>       chat, search, multiline, ascii_preferred, ascii_only,
                      url, or password
  --close-after <n>   Send close_keyboard after n commits with text
  --refuse            Refuse every commit (accepted: false)
  --timeout <s>       Give up after s seconds without a message (default 120)
  --help              Show this help
";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("trimasel-protocol-client: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args = Args::parse(std::env::args().skip(1), &["refuse", "help"])?;
    if args.flag("help") || (args.positional.is_empty() && args.names().next().is_none()) {
        print!("{HELP}");
        return Ok(());
    }
    let known = [
        "endpoint",
        "name",
        "field",
        "text",
        "cursor",
        "hint",
        "close-after",
        "refuse",
        "timeout",
        "help",
    ];
    if let Some(bad) = args.names().find(|n| !known.contains(n)) {
        return Err(format!("unknown option --{bad} (see --help)"));
    }
    let Some(command) = args.positional.first() else {
        return Err("missing command (see --help)".into());
    };
    type Handler = fn(&ProtocolClient<LocalStream>, &Args, Duration) -> Result<(), String>;
    let handler: Handler = match command.as_str() {
        "demo" => demo,
        "ping" => ping,
        "repl" => |client, _, _| repl(client),
        other => return Err(format!("unknown command {other} (see --help)")),
    };
    if let Some(extra) = args.positional.get(1) {
        return Err(format!("unexpected argument {extra} (see --help)"));
    }
    let endpoint = match args.value("endpoint") {
        Some(e) => e.to_owned(),
        None => local::default_endpoint().map_err(|e| format!("no default endpoint: {e}"))?,
    };
    let timeout = Duration::from_secs(
        args.value("timeout")
            .map(|t| t.parse().map_err(|_| "--timeout needs seconds"))
            .transpose()?
            .unwrap_or(120),
    );
    let stream = local::connect(&endpoint, Duration::from_secs(5))
        .map_err(|e| format!("cannot connect to {endpoint}: {e}"))?;
    let client = ProtocolClient::new(stream, true).map_err(|e| e.to_string())?;
    handler(&client, &args, timeout)
}

fn send(client: &ProtocolClient<LocalStream>, m: ClientMessage) -> Result<(), String> {
    println!("-> {}", m.encode());
    client.send(&m).map_err(|e| format!("send failed: {e}"))
}

fn recv(client: &ProtocolClient<LocalStream>, timeout: Duration) -> Result<ServerMessage, String> {
    let m = client.recv_skipping_pings(timeout).map_err(|e| match e {
        RecvError::Timeout => format!("no message from TRIMASEL within {}s", timeout.as_secs()),
        other => other.to_string(),
    })?;
    println!("<- {}", m.encode());
    if let ServerMessage::Error(e) = &m
        && !e.recoverable
    {
        return Err(format!(
            "TRIMASEL ended the connection: {:?}: {}",
            e.code, e.message
        ));
    }
    Ok(m)
}

fn hello(
    client: &ProtocolClient<LocalStream>,
    args: &Args,
    timeout: Duration,
) -> Result<(), String> {
    send(
        client,
        ClientMessage::Hello(Hello {
            client_name: args
                .value("name")
                .unwrap_or("trimasel-protocol-client")
                .to_owned(),
            client_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
            capabilities: Vec::new(),
        }),
    )?;
    match recv(client, timeout)? {
        ServerMessage::Welcome(w) => {
            println!(
                "welcome: protocol v{}, TRIMASEL {}, conversion {:?}",
                w.protocol_version, w.server_version, w.engine_status
            );
            Ok(())
        }
        other => Err(format!("expected welcome, got {}", other.type_name())),
    }
}

fn parse_hint(hint: &str) -> Result<FieldHint, String> {
    Ok(match hint {
        "chat" => FieldHint::Chat,
        "search" => FieldHint::Search,
        "multiline" => FieldHint::Multiline,
        "ascii_preferred" => FieldHint::AsciiPreferred,
        "ascii_only" => FieldHint::AsciiOnly,
        "url" => FieldHint::Url,
        "password" => FieldHint::Password,
        other => return Err(format!("unknown hint {other}")),
    })
}

fn demo(
    client: &ProtocolClient<LocalStream>,
    args: &Args,
    timeout: Duration,
) -> Result<(), String> {
    hello(client, args, timeout)?;
    let text = args.value("text").unwrap_or("").to_owned();
    let cursor = args
        .value("cursor")
        .map(|c| c.parse::<u32>().map_err(|_| "--cursor needs a number"))
        .transpose()?;
    let close_after = args
        .value("close-after")
        .map(|c| {
            c.parse::<usize>()
                .map_err(|_| "--close-after needs a number")
        })
        .transpose()?;
    let hint = parse_hint(args.value("hint").unwrap_or("chat"))?;
    let mut field = FieldText::new(&text, cursor, None).map_err(|e| e.to_string())?;
    let session_id = format!("demo-{}", std::process::id());
    send(
        client,
        ClientMessage::OpenKeyboard(OpenKeyboard {
            session_id: session_id.clone(),
            request_id: Some("open-1".into()),
            field_id: args.value("field").unwrap_or("demo-field").to_owned(),
            initial_text: text,
            cursor_pos: cursor,
            selection_end: None,
            field_hint: hint,
            purpose: Some("Test client".into()),
            max_length: None,
            anchor_pose: None,
        }),
    )?;
    match recv(client, timeout)? {
        ServerMessage::KeyboardOpened(k) if k.session_id == session_id => {}
        ServerMessage::KeyboardOpened(_) => {
            return Err("keyboard_opened for a different session".into());
        }
        ServerMessage::Error(e) => {
            return Err(format!("open_keyboard failed: {:?}: {}", e.code, e.message));
        }
        other => {
            return Err(format!(
                "expected keyboard_opened, got {}",
                other.type_name()
            ));
        }
    }
    println!("type on TRIMASEL's keyboard now");
    let refuse = args.flag("refuse");
    let mut text_commits = 0usize;
    let mut close_sent = false;
    loop {
        match recv(client, timeout)? {
            ServerMessage::CompositionUpdate(c) => println!("composition: {:?}", c.preedit),
            ServerMessage::Commit(c) => {
                if !refuse {
                    match c.edit_mode {
                        EditMode::ReplaceAll => field.replace(&c.text, c.cursor_pos),
                        EditMode::InsertAtCursor | EditMode::ReplaceSelection => {
                            field.insert(&c.text);
                        }
                    }
                }
                // TRIMASEL may already have closed the connection (for
                // example after a submit); keep reading what it sent.
                if let Err(e) = send(
                    client,
                    ClientMessage::CommitAck(CommitAck {
                        session_id: c.session_id.clone(),
                        commit_id: c.commit_id,
                        accepted: !refuse,
                        updated_text: Some(field.text()),
                        updated_cursor_pos: Some(field.cursor() as u32),
                    }),
                ) {
                    println!("could not acknowledge commit {}: {e}", c.commit_id);
                }
                println!("field: {:?}", field.text());
                if !refuse && c.submit_field {
                    println!("submitted: {:?}", field.text());
                }
                if !c.text.is_empty() && c.edit_mode != EditMode::ReplaceAll {
                    text_commits += 1;
                }
                if close_after.is_some_and(|n| text_commits >= n) && !close_sent {
                    close_sent = true;
                    send(
                        client,
                        ClientMessage::CloseKeyboard(CloseKeyboard {
                            session_id: session_id.clone(),
                            reason: CloseRequestReason::FieldClosed,
                        }),
                    )?;
                }
            }
            ServerMessage::KeyboardClosed(k) => {
                println!(
                    "keyboard closed: reason={:?} has_draft={}; field: {:?}",
                    k.reason,
                    k.has_draft,
                    field.text()
                );
                return Ok(());
            }
            ServerMessage::Error(e) => println!("error: {:?}: {}", e.code, e.message),
            _ => {}
        }
    }
}

fn ping(
    client: &ProtocolClient<LocalStream>,
    args: &Args,
    timeout: Duration,
) -> Result<(), String> {
    hello(client, args, timeout)?;
    let start = Instant::now();
    send(client, ClientMessage::Ping(Ping { ts_ms: 1 }))?;
    match recv(client, timeout)? {
        ServerMessage::Pong(p) if p.ts_ms == 1 => {
            println!("pong in {} µs", start.elapsed().as_micros());
            Ok(())
        }
        other => Err(format!("expected pong, got {}", other.type_name())),
    }
}

fn repl(client: &ProtocolClient<LocalStream>) -> Result<(), String> {
    println!("type one JSON message per line; Ctrl+Z (Windows) or Ctrl+D ends");
    let sender = client.sender();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            if let Err(e) = sender.send_frame(&line) {
                eprintln!("send failed: {e}");
                break;
            }
        }
        sender.close();
    });
    loop {
        match client.next(Duration::from_secs(3600)) {
            Some(Incoming::Message(m)) => println!("<- {}", m.encode()),
            Some(Incoming::Invalid(d)) => println!("<- invalid frame: {d}"),
            Some(Incoming::Closed) => {
                println!("connection closed");
                return Ok(());
            }
            None => {}
        }
    }
}
