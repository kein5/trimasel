//! Protocol-level tests of `MozcIpcBackend` against an in-process fake
//! server (no conversion bundle needed; runs on every platform).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use prost::Message;
use trimasel_conversion::{ConversionEngine, EngineFlavor};
use trimasel_mozc::proto::mozc::commands::{Input, Output, input::CommandType};
use trimasel_mozc::proto::mozc::config::Config;
use trimasel_mozc::proto::mozc::ipc::IpcPathInfo;
use trimasel_mozc::{IPC_PROTOCOL_VERSION, MozcBackendConfig, MozcIpcBackend};
use trimasel_platform::{
    IpcTransport, LaunchSpec, Launched, ProcessSupervisor, SupervisorError, TransportError,
};

const SERVER_PID: u32 = 4242;

#[derive(Debug, Default)]
struct FakeSupervisor {
    running: bool,
}

impl ProcessSupervisor for FakeSupervisor {
    fn launch(&mut self, _: &LaunchSpec) -> Result<Launched, SupervisorError> {
        self.running = true;
        Ok(Launched {
            main_pid: SERVER_PID,
        })
    }
    fn main_pid(&self) -> Option<u32> {
        self.running.then_some(SERVER_PID)
    }
    fn is_main_alive(&self) -> bool {
        self.running
    }
    fn member_pids(&self) -> Vec<u32> {
        self.main_pid().into_iter().collect()
    }
    fn shutdown(&mut self) {
        self.running = false;
    }
}

/// Answers every request like a healthy server and records the command
/// types it received.
#[derive(Clone, Debug, Default)]
struct FakeTransport {
    received: Arc<Mutex<Vec<CommandType>>>,
}

impl IpcTransport for FakeTransport {
    fn round_trip(
        &self,
        _endpoint: &str,
        request: &[u8],
        expected_server_pid: Option<u32>,
        _timeout: Duration,
    ) -> Result<Vec<u8>, TransportError> {
        assert_eq!(expected_server_pid, Some(SERVER_PID));
        let input = Input::decode(request).expect("valid request");
        let kind = input.r#type();
        self.received.lock().unwrap().push(kind);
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
    transport.received.lock().unwrap().clear();

    engine.clear_user_history().expect("clear");
    assert_eq!(
        *transport.received.lock().unwrap(),
        vec![
            CommandType::ClearUserHistory,
            CommandType::ClearUserPrediction
        ]
    );
    engine.stop();
}

#[test]
fn clear_user_history_needs_a_running_server() {
    let profile = profile_dir("stopped");
    let config =
        MozcBackendConfig::new(EngineFlavor::UpstreamMozc, PathBuf::from("bundle"), profile);
    let mut engine =
        MozcIpcBackend::new(config, FakeSupervisor::default(), FakeTransport::default());
    assert!(engine.clear_user_history().is_err());
}
