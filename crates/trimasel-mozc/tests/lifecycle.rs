//! Process lifecycle and degradation tests against a real bundle.
#![cfg(windows)]

mod common;

#[path = "common/crash.rs"]
mod crash;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use trimasel_conversion::{
    ConversionEngine, EngineAction, EngineFlavor, EngineHealth, Key, ResilientEngine,
    RestartPolicy, ZenzSettings,
};

#[test]
fn exit_code_259_does_not_mean_the_process_is_still_running() {
    assert!(common::alive(std::process::id()));
    let mut child = Command::new("cmd.exe")
        .args(["/d", "/c", "exit 259"])
        .spawn()
        .unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(259));
    // Retain the child handle so Windows keeps the exited process object.
    assert!(!common::alive(child.id()));
}

#[test]
#[should_panic(expected = "invalid process ID")]
fn an_invalid_pid_cannot_prove_cleanup() {
    common::alive(0);
}

/// Exercise conversion before shutdown, including Zenz when a model is present.
fn start_conversion(
    flavor: EngineFlavor,
    dir: PathBuf,
    profile: &common::TestProfile,
) -> trimasel_mozc::WindowsMozcBackend {
    let mut cfg = common::config(flavor, dir, profile);
    let with_model = cfg.zenz_model.is_some();
    cfg.zenz = ZenzSettings {
        enabled: with_model,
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
    if !with_model {
        let state = engine.send_action(s, EngineAction::Convert).unwrap();
        assert!(state.preedit.focused_segment().is_some());
    }
    engine
}

#[test]
#[ignore = "requires TRIMASEL_TEST_MOZKEY_DIR"]
fn no_orphans_after_normal_stop() {
    check_normal_stop(EngineFlavor::Mozkey, common::mozkey_bundle());
}

#[test]
#[ignore = "requires TRIMASEL_TEST_UPSTREAM_MOZC_DIR"]
fn upstream_no_orphans_after_normal_stop() {
    check_normal_stop(EngineFlavor::UpstreamMozc, common::upstream_bundle());
}

fn check_normal_stop(flavor: EngineFlavor, dir: PathBuf) {
    let _g = common::serial();
    let profile = common::TestProfile::new("stop");
    let mut engine = start_conversion(flavor, dir, &profile);
    let pids = engine.supervised_pids();
    eprintln!("job members before stop: {pids:?}");
    assert!(pids.contains(&engine.server_pid().unwrap()));
    engine.stop();
    let left = common::wait_gone(&pids, Duration::from_secs(5));
    assert!(left.is_empty(), "orphans after stop: {left:?}");
}

/// The parent stops this test process after it reports its own job members.
fn helper_host_process(flavor: EngineFlavor, dir: PathBuf, profile_path: std::ffi::OsString) -> ! {
    let profile = common::TestProfile::borrowed(profile_path.into());
    let engine = start_conversion(flavor, dir, &profile);
    let members = engine.supervised_pids();
    assert!(members.contains(&engine.server_pid().expect("running server")));
    let pids: Vec<String> = members.iter().map(u32::to_string).collect();
    println!("PIDS={}", pids.join(","));
    std::thread::sleep(Duration::from_secs(120));
    panic!("host was not stopped by the parent");
}

#[test]
#[ignore = "requires TRIMASEL_TEST_MOZKEY_DIR"]
fn no_orphans_after_host_crash() {
    check_host_crash(
        EngineFlavor::Mozkey,
        common::mozkey_bundle(),
        "no_orphans_after_host_crash",
    );
}

#[test]
#[ignore = "requires TRIMASEL_TEST_UPSTREAM_MOZC_DIR"]
fn upstream_no_orphans_after_host_crash() {
    check_host_crash(
        EngineFlavor::UpstreamMozc,
        common::upstream_bundle(),
        "upstream_no_orphans_after_host_crash",
    );
}

fn check_host_crash(flavor: EngineFlavor, dir: PathBuf, test_name: &str) {
    let _g = common::serial();
    if let Some(path) = std::env::var_os("TRIMASEL_TEST_HELPER_PROFILE") {
        helper_host_process(flavor, dir, path);
    }
    let profile = common::TestProfile::new("crash");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            test_name,
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("TRIMASEL_TEST_HELPER_PROFILE", &profile.0)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let pids = crash::crash_host(&mut child, Duration::from_secs(90)).unwrap();
    eprintln!("job members of the crashed host: {pids:?}");
    let left = common::wait_gone(&pids, Duration::from_secs(5));
    assert!(left.is_empty(), "orphans after host crash: {left:?}");
}

#[test]
fn startup_failure_degrades_to_ascii() {
    check_startup_failure(EngineFlavor::Mozkey);
}

#[test]
fn upstream_startup_failure_degrades_to_ascii() {
    check_startup_failure(EngineFlavor::UpstreamMozc);
}

fn check_startup_failure(flavor: EngineFlavor) {
    let _g = common::serial();
    let profile = common::TestProfile::new("nostart");
    let empty = profile.0.with_file_name("empty");
    std::fs::create_dir_all(&empty).unwrap();
    // The missing server must be the only failure, even with a stale GGUF path.
    let config = common::config_without_model(flavor, empty, &profile);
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
    check_server_restart(EngineFlavor::Mozkey, common::mozkey_bundle());
}

#[test]
#[ignore = "requires TRIMASEL_TEST_UPSTREAM_MOZC_DIR"]
fn upstream_server_crash_falls_back_then_restarts() {
    check_server_restart(EngineFlavor::UpstreamMozc, common::upstream_bundle());
}

fn check_server_restart(flavor: EngineFlavor, dir: PathBuf) {
    let _g = common::serial();
    let profile = common::TestProfile::new("restart");
    // Keep a handle to this test's server before moving the running backend
    // into the wrapper. Starting a healthy backend again reuses the server.
    let mut backend = common::backend(flavor, dir, &profile);
    backend.start().unwrap();
    let pid = backend.server_pid().expect("running server");
    assert!(backend.supervised_pids().contains(&pid));
    let server = common::open_test_server(pid);
    let policy = RestartPolicy {
        backoff: vec![Duration::from_millis(200)],
    };
    let mut engine = ResilientEngine::new(Box::new(backend), policy);
    engine.start().unwrap();
    assert_eq!(engine.health(), EngineHealth::Ready);
    let s = engine.create_session().unwrap();
    let st = engine.send_key(s, 'a'.into()).unwrap();
    assert_eq!(st.preedit.text(), "あ");

    common::crash_test_server(server);

    // The next key is not lost: it is committed as ASCII.
    let st = engine.send_key(s, 'b'.into()).unwrap();
    assert_eq!(st.committed.as_deref(), Some("b"));
    assert!(matches!(engine.health(), EngineHealth::Degraded { .. }));

    // After the backoff, a fresh server (in a fresh job) takes over.
    std::thread::sleep(Duration::from_millis(300));
    let st = engine.send_key(s, 'k'.into()).unwrap();
    assert!(engine.is_primary_active());
    assert_eq!(st.preedit.text(), "ｋ");
    let st = engine.send_key(s, 'a'.into()).unwrap();
    assert_eq!(st.preedit.text(), "か");
    let st = engine.send_key(s, Key::Enter.into()).unwrap();
    assert_eq!(st.committed.as_deref(), Some("か"));
    assert!(st.is_idle());
    engine.stop();
}

#[test]
fn crash_targets_the_selected_child_of_the_same_executable() {
    if std::env::var_os("TRIMASEL_TEST_WAIT_FOR_EOF").is_some() {
        std::io::copy(&mut std::io::stdin(), &mut std::io::sink()).unwrap();
        return;
    }
    let spawn = || {
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "crash_targets_the_selected_child_of_the_same_executable",
            ])
            .env("TRIMASEL_TEST_WAIT_FOR_EOF", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut other = spawn();
    let mut selected = spawn();
    let handle = common::open_test_server(selected.id());
    common::crash_test_server(handle);
    assert_eq!(selected.wait().unwrap().code(), Some(0xDEAD));
    assert!(other.try_wait().unwrap().is_none());
    // wait closes stdin, letting the untouched child finish normally.
    assert!(other.wait().unwrap().success());
}
