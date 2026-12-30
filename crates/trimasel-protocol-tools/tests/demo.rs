//! Runs the standalone test client against the headless host as separate
//! processes: hello → open_keyboard → composition_update → commit /
//! commit_ack → close_keyboard → keyboard_closed.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

fn endpoint(name: &str) -> String {
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\trimasel-test-{}-{name}", std::process::id())
    }
    #[cfg(unix)]
    {
        format!("demo-{}-{name}.sock", std::process::id())
    }
}

// Unix socket addresses have a short byte limit. Give the two children the
// same working directory so only the file name needs to fit in the address.
// Changing the test process's working directory would affect parallel tests.
fn tool(executable: &str) -> Command {
    let mut command = Command::new(executable);
    if cfg!(unix) {
        command.current_dir(env!("CARGO_TARGET_TMPDIR"));
    }
    command
}

fn client_command() -> Command {
    tool(env!("CARGO_BIN_EXE_trimasel-protocol-client"))
}

fn host_command() -> Command {
    tool(env!("CARGO_BIN_EXE_trimasel-protocol-host"))
}

/// Starts the host and waits until it listens. Returns the child and a
/// channel with its remaining stdout lines.
fn start_host(endpoint: &str, script: &str) -> (std::process::Child, mpsc::Receiver<String>) {
    let mut host = host_command()
        .args([
            "--endpoint",
            endpoint,
            "--engine",
            "echo",
            "--once",
            "--type",
            script,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let (tx, rx) = mpsc::channel();
    let stdout = host.stdout.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { return };
            if tx.send(line).is_err() {
                return;
            }
        }
    });
    let first = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(first, format!("listening {endpoint}"));
    (host, rx)
}

#[test]
fn client_shows_help_without_arguments_or_with_help_flag() {
    for args in [&[][..], &["--help"][..]] {
        let output = client_command().args(args).output().unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("Usage:"));
    }
}

#[test]
fn invalid_client_commands_report_usage_errors_without_a_host() {
    let endpoint = endpoint("no-host");
    for (args, expected) in [
        (&[][..], "missing command"),
        (&["--bogus", "value"][..], "unknown option --bogus"),
        (&["pign"][..], "unknown command pign"),
        (&["ping", "demo"][..], "unexpected argument demo"),
    ] {
        let output = client_command()
            .args(args)
            .args(["--endpoint", &endpoint])
            .output()
            .unwrap();
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn demo_reports_a_rejected_open_without_prompting_for_input() {
    let endpoint = endpoint("rejected-open");
    let (mut host, _lines) = start_host(&endpoint, "x");
    let result = client_command()
        .args([
            "demo",
            "--endpoint",
            &endpoint,
            "--field",
            &"x".repeat(257),
            "--timeout",
            "2",
        ])
        .output();
    // A rejected open never starts a session, so --once cannot stop the
    // host. Killing it also skips the Unix listener's normal cleanup.
    let _ = host.kill();
    host.wait().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        let socket = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(&endpoint);
        assert_eq!(socket.file_name().unwrap(), endpoint.as_str());
        if socket.try_exists().unwrap() {
            assert!(socket.symlink_metadata().unwrap().file_type().is_socket());
            std::fs::remove_file(socket).unwrap();
        }
    }

    let client = result.unwrap();
    let error = String::from_utf8_lossy(&client.stderr);
    let out = String::from_utf8_lossy(&client.stdout);
    assert!(!client.status.success());
    assert!(error.contains("InvalidField"), "{error}");
    assert!(error.contains("field_id"), "{error}");
    assert!(!out.contains("type on TRIMASEL"), "{out}");
}

#[test]
fn test_client_runs_a_full_session_against_the_headless_host() {
    let endpoint = endpoint("full");
    let (mut host, host_lines) = start_host(&endpoint, "hello{space}{enter}");

    let client = client_command()
        .args([
            "demo",
            "--endpoint",
            &endpoint,
            "--text",
            "前の文。",
            "--close-after",
            "1",
            "--timeout",
            "10",
        ])
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&client.stdout);
    assert!(
        client.status.success(),
        "client failed: {}\n{out}",
        String::from_utf8_lossy(&client.stderr)
    );
    // Each step of the flow, in order.
    let steps = [
        r#"-> {"v":1,"type":"hello""#,
        r#"<- {"v":1,"type":"welcome","protocol_version":1"#,
        r#"-> {"v":1,"type":"open_keyboard""#,
        r#"<- {"v":1,"type":"keyboard_opened""#,
        "type on TRIMASEL",
        r#"<- {"v":1,"type":"composition_update""#,
        r#"<- {"v":1,"type":"commit""#,
        r#"-> {"v":1,"type":"commit_ack""#,
        r#"-> {"v":1,"type":"close_keyboard""#,
        r#"<- {"v":1,"type":"keyboard_closed""#,
    ];
    let mut rest = out.as_ref();
    for step in steps {
        let at = rest
            .find(step)
            .unwrap_or_else(|| panic!("missing {step} in order:\n{out}"));
        rest = &rest[at + step.len()..];
    }
    assert!(out.contains(r#""text":"HELLO""#), "{out}");
    assert!(
        out.contains(
            r#"keyboard closed: reason=ClientClosed has_draft=false; field: "前の文。HELLO""#
        ),
        "{out}"
    );

    // The host saw the context and exits after the session (--once).
    let status = host.wait().unwrap();
    assert!(status.success());
    let host_out: Vec<String> = host_lines.try_iter().collect();
    assert!(
        host_out.iter().any(|line| {
            line.starts_with(r#"composition "hello" "#)
                && line.ends_with("async_pending=false zenz_applied=false")
        }),
        "{host_out:?}"
    );
    assert!(
        host_out
            .iter()
            .any(|l| l.starts_with("opened ") && l.contains(r#"preceding="前の文。""#)),
        "{host_out:?}"
    );
    assert!(
        host_out
            .iter()
            .any(|l| l.starts_with("closed ") && l.contains("reason=ClientClosed")),
        "{host_out:?}"
    );
}

#[test]
fn password_field_gets_raw_ascii_commits_without_composition() {
    let endpoint = endpoint("pw");
    let (mut host, _lines) = start_host(&endpoint, "pw1{enter}");
    let client = client_command()
        .args([
            "demo",
            "--endpoint",
            &endpoint,
            "--hint",
            "password",
            "--text",
            "user:",
            "--timeout",
            "10",
        ])
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&client.stdout);
    assert!(client.status.success(), "{out}");
    assert!(!out.contains(r#""type":"composition_update""#), "{out}");
    for c in ["p", "w", "1"] {
        assert!(out.contains(&format!(r#""text":"{c}""#)), "{out}");
    }
    assert!(out.contains(r#"submitted: "user:pw1""#), "{out}");
    assert!(out.contains("reason=Submitted"), "{out}");
    assert!(host.wait().unwrap().success());
}

#[test]
fn refusing_a_commit_keeps_the_field_unchanged_and_preserves_a_draft() {
    let endpoint = endpoint("refuse");
    let (mut host, lines) = start_host(&endpoint, "hello{space}{enter}");
    let client = client_command()
        .args([
            "demo",
            "--endpoint",
            &endpoint,
            "--text",
            "前🦀後",
            "--cursor",
            "2",
            "--refuse",
            "--close-after",
            "1",
            "--timeout",
            "10",
        ])
        .output()
        .unwrap();
    if !client.status.success() {
        let _ = host.kill();
    }
    let status = host.wait().unwrap();
    let out = String::from_utf8_lossy(&client.stdout);
    assert!(
        client.status.success(),
        "{}\n{out}",
        String::from_utf8_lossy(&client.stderr)
    );
    assert!(status.success());
    assert!(out.contains(r#""accepted":false"#), "{out}");
    assert!(out.contains(r#"has_draft=true; field: "前🦀後""#), "{out}");
    assert!(lines.iter().any(|line| line.contains(r#"refused "HELLO""#)));
}

#[test]
fn refused_submit_does_not_report_the_field_as_submitted() {
    let endpoint = endpoint("refuse-submit");
    let (mut host, _lines) = start_host(&endpoint, "{submit}");
    let client = client_command()
        .args([
            "demo",
            "--endpoint",
            &endpoint,
            "--text",
            "draft",
            "--refuse",
            "--timeout",
            "10",
        ])
        .output()
        .unwrap();
    if !client.status.success() {
        let _ = host.kill();
    }
    let status = host.wait().unwrap();
    let out = String::from_utf8_lossy(&client.stdout);
    assert!(client.status.success() && status.success(), "{out}");
    assert!(out.contains(r#""submit_field":true"#), "{out}");
    assert!(out.contains(r#""accepted":false"#), "{out}");
    assert!(out.contains("reason=Submitted"), "{out}");
    assert!(
        !out.lines().any(|line| line.starts_with("submitted:")),
        "{out}"
    );
}

#[test]
fn bad_host_arguments_fail_before_listening() {
    for (args, reason) in [
        (["--engine", "unknown"], "unknown engine"),
        (["--type", "{wait:-1}"], "needs milliseconds"),
        (["--typo", "x"], "unknown option --typo"),
    ] {
        let out = host_command()
            .args(["--endpoint", &endpoint("bad")])
            .args(args)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains(reason));
    }
}
