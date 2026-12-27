//! Process lifecycle and degradation tests against a real bundle.
#![cfg(windows)]

mod common;

use std::io::BufRead;
use std::process::{Command, Stdio};
use std::time::Duration;

use trimasel_conversion::{
    ConversionEngine, EngineFlavor, EngineHealth, Key, ResilientEngine, RestartPolicy, ZenzSettings,
};

/// Starts Zenz once so the scorer and llama-server join the job.
fn start_with_zenz(
    dir: std::path::PathBuf,
    profile: &common::TestProfile,
) -> trimasel_mozc::WindowsMozcBackend {
    let mut cfg = common::config(EngineFlavor::Mozkey, dir, profile);
    cfg.zenz = ZenzSettings {
        enabled: cfg.zenz_model.is_some(),
        ..cfg.zenz
    };
    let mut engine = trimasel_mozc::WindowsMozcBackend::windows(cfg);
    engine.start().expect("start");
    let s = engine.create_session().unwrap();
    engine.set_context(s, "今日は", "").unwrap();
    for c in "tenkidesu".chars() {
        engine.send_key(s, c.into()).unwrap();
    }
    engine.settle_async(s, Duration::from_secs(8)).unwrap();
    engine
}

#[test]
#[ignore = "requires TRIMASEL_TEST_MOZKEY_DIR"]
fn no_orphans_after_normal_stop() {
    let _g = common::serial();
    let dir = common::mozkey_bundle();
    let profile = common::TestProfile::new("stop");
    let mut engine = start_with_zenz(dir, &profile);
    let pids = engine.supervised_pids();
    eprintln!("job members before stop: {pids:?}");
    assert!(pids.contains(&engine.server_pid().unwrap()));
    engine.stop();
    let left = common::wait_gone(&pids, Duration::from_secs(5));
    assert!(left.is_empty(), "orphans after stop: {left:?}");
}

/// Helper run in a child process by `no_orphans_after_host_crash`: starts
/// the backend, prints the job members, and waits to be killed.
#[test]
fn helper_host_process() {
    if std::env::var_os("TRIMASEL_TEST_HELPER").is_none() {
        return;
    }
    let dir = std::path::PathBuf::from(std::env::var_os("TRIMASEL_TEST_MOZKEY_DIR").unwrap());
    let profile = common::TestProfile::borrowed(std::path::PathBuf::from(
        std::env::var_os("TRIMASEL_TEST_HELPER_PROFILE").unwrap(),
    ));
    let engine = start_with_zenz(dir, &profile);
    let pids: Vec<String> = engine
        .supervised_pids()
        .iter()
        .map(u32::to_string)
        .collect();
    println!("PIDS={}", pids.join(","));
    std::thread::sleep(Duration::from_secs(120));
    drop(engine);
}

#[test]
#[ignore = "requires TRIMASEL_TEST_MOZKEY_DIR"]
fn no_orphans_after_host_crash() {
    let _g = common::serial();
    let _dir = common::mozkey_bundle();
    let profile = common::TestProfile::new("crash");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "helper_host_process",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("TRIMASEL_TEST_HELPER", "1")
        .env("TRIMASEL_TEST_HELPER_PROFILE", &profile.0)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut pids = Vec::new();
    for line in std::io::BufReader::new(stdout).lines() {
        let line = line.unwrap();
        // libtest may print "test helper_host_process ... " on the same line.
        if let Some(list) = line.split_once("PIDS=").map(|(_, l)| l.trim()) {
            pids = list.split(',').map(|p| p.parse::<u32>().unwrap()).collect();
            break;
        }
    }
    assert!(!pids.is_empty(), "helper did not report its job members");
    eprintln!("job members of the crashed host: {pids:?}");
    // Simulated crash of the host (TerminateProcess, no cleanup code runs).
    child.kill().unwrap();
    child.wait().unwrap();
    let left = common::wait_gone(&pids, Duration::from_secs(5));
    assert!(left.is_empty(), "orphans after host crash: {left:?}");
}

#[test]
fn startup_failure_degrades_to_ascii() {
    let _g = common::serial();
    let profile = common::TestProfile::new("nostart");
    let empty = profile.0.with_file_name("empty");
    std::fs::create_dir_all(&empty).unwrap();
    // The missing server must be the only failure, even with a stale GGUF path.
    let config = common::config_without_model(EngineFlavor::Mozkey, empty, &profile);
    let backend = trimasel_mozc::WindowsMozcBackend::windows(config);
    let mut engine = ResilientEngine::new(Box::new(backend), RestartPolicy::default());
    engine.start().unwrap();
    assert!(matches!(engine.health(), EngineHealth::Degraded { .. }));
    let s = engine.create_session().unwrap();
    let mut typed = String::new();
    for c in "hello".chars() {
        typed.push_str(&engine.send_key(s, c.into()).unwrap().committed.unwrap());
    }
    assert_eq!(typed, "hello");
    assert!(!engine.send_key(s, Key::Enter.into()).unwrap().consumed);
}

#[test]
#[ignore = "requires TRIMASEL_TEST_MOZKEY_DIR"]
fn server_crash_falls_back_then_restarts() {
    let _g = common::serial();
    let dir = common::mozkey_bundle();
    let profile = common::TestProfile::new("restart");
    let backend = common::backend(EngineFlavor::Mozkey, dir, &profile);
    let policy = RestartPolicy {
        backoff: vec![Duration::from_millis(200)],
    };
    let mut engine = ResilientEngine::new(Box::new(backend), policy);
    engine.start().unwrap();
    assert_eq!(engine.health(), EngineHealth::Ready);
    let s = engine.create_session().unwrap();
    let st = engine.send_key(s, 'a'.into()).unwrap();
    assert_eq!(st.preedit.text(), "あ");

    // Find and kill mozc_server.exe from outside, as a crash would.
    let server = find_process("mozc_server.exe").expect("server running");
    assert!(common::terminate(server));
    common::wait_gone(&[server], Duration::from_secs(5));

    // The next key is not lost: it is committed as ASCII.
    let st = engine.send_key(s, 'b'.into()).unwrap();
    assert_eq!(st.committed.as_deref(), Some("b"));
    assert!(matches!(engine.health(), EngineHealth::Degraded { .. }));

    // After the backoff, a fresh server (in a fresh job) takes over.
    std::thread::sleep(Duration::from_millis(300));
    let st = engine.send_key(s, 'k'.into()).unwrap();
    assert!(engine.is_primary_active());
    assert_eq!(st.preedit.text(), "ｋ");
    engine.stop();
}

/// PID of a running `name` whose image lies in the test bundle folder.
fn find_process(name: &str) -> Option<u32> {
    let dir = std::path::PathBuf::from(std::env::var_os("TRIMASEL_TEST_MOZKEY_DIR")?);
    let out = Command::new("tasklist")
        .args(["/FI", &format!("IMAGENAME eq {name}"), "/FO", "CSV", "/NH"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .filter_map(|l| l.split(',').nth(1)?.trim_matches('"').parse::<u32>().ok())
        .find(|pid| common::image_path(*pid).is_some_and(|p| p.starts_with(&dir)))
}
