//! Shared helpers for the bundle tests.
//!
//! The tests run against a real conversion bundle on Windows. Point them at
//! a bundle folder (made by `scripts/assemble-mozc-bundle.ps1`):
//!
//! - `TRIMASEL_TEST_MOZKEY_DIR`: Mozkey bundle (`mozc_server.exe`,
//!   `mozc_zenz_scorer.exe`, `llama-server.exe`, `trimasel_mozc_launcher.exe`,
//!   and for the Zenz test `models\zenz-v3.2-small-Q5_K_M.gguf`).
//! - `TRIMASEL_TEST_UPSTREAM_MOZC_DIR`: upstream `google/mozc` bundle with
//!   the isolation patch (D14 switch test).
//!
//! Run the bundle tests with `--ignored`. Missing fixtures fail the selected test.
//! Only one TRIMASEL conversion server can run per Windows user, so every
//! test takes [`serial`] first.

#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use trimasel_conversion::{EngineFlavor, ZenzSettings};
use trimasel_mozc::{MozcBackendConfig, WindowsMozcBackend};

static SERIAL: Mutex<()> = Mutex::new(());

pub fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn bundle(var: &str) -> PathBuf {
    let path = std::env::var_os(var)
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| panic!("set {var} to the bundle folder"));
    let dir = PathBuf::from(path);
    assert!(
        dir.join("mozc_server.exe").is_file(),
        "{var}={} has no mozc_server.exe",
        dir.display()
    );
    dir
}

pub fn mozkey_bundle() -> PathBuf {
    bundle("TRIMASEL_TEST_MOZKEY_DIR")
}

pub fn upstream_bundle() -> PathBuf {
    bundle("TRIMASEL_TEST_UPSTREAM_MOZC_DIR")
}

mod profile;
pub use profile::TestProfile;

impl TestProfile {
    pub fn new(name: &str) -> Self {
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA"));
        assert!(local.is_absolute());
        Self::reserve(&local.join("trimasel-test"), name)
    }
}

pub fn config_without_model(
    flavor: EngineFlavor,
    dir: PathBuf,
    profile: &TestProfile,
) -> MozcBackendConfig {
    let mut c = MozcBackendConfig::new(flavor, dir, profile.0.clone());
    // Deterministic results: no learning between test cases.
    c.zenz = ZenzSettings {
        history: trimasel_conversion::HistoryMode::Off,
        ..Default::default()
    };
    c.request_timeout = Duration::from_secs(5);
    c
}

pub fn config(flavor: EngineFlavor, dir: PathBuf, profile: &TestProfile) -> MozcBackendConfig {
    let mut c = config_without_model(flavor, dir, profile);
    if flavor == EngineFlavor::Mozkey {
        use trimasel_models::{ModelStore, ZENZ_V3_2_SMALL};
        let supplied = std::env::var_os("TRIMASEL_TEST_GGUF").map(PathBuf::from);
        let bundled = c
            .server_dir
            .join("models")
            .join(ZENZ_V3_2_SMALL.local_file_name);
        if let Some(source) = supplied.or_else(|| bundled.is_file().then_some(bundled)) {
            let store = ModelStore::new(profile.0.parent().unwrap().join("models"));
            let model = store
                .install_from_file(&ZENZ_V3_2_SMALL, &source)
                .expect("verify test model");
            c.zenz_model = Some(model.path().to_owned());
        }
    }
    c
}

pub fn backend(flavor: EngineFlavor, dir: PathBuf, profile: &TestProfile) -> WindowsMozcBackend {
    WindowsMozcBackend::windows(config(flavor, dir, profile))
}

/// A failed query cannot prove that the process has exited.
pub fn alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_INVALID_PARAMETER, GetLastError, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    assert_ne!(pid, 0, "invalid process ID");
    // SAFETY: the process handle has synchronize access and is closed after the poll.
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            let error = GetLastError();
            assert_eq!(
                error, ERROR_INVALID_PARAMETER,
                "cannot open PID {pid}: {error}"
            );
            return false;
        }
        // Exit code 259 is also STILL_ACTIVE. Check the process signal instead.
        let status = WaitForSingleObject(h, 0);
        let error = GetLastError();
        CloseHandle(h);
        match status {
            WAIT_TIMEOUT => true,
            WAIT_OBJECT_0 => false,
            _ => panic!("cannot poll PID {pid}: status {status}, error {error}"),
        }
    }
}

/// Waits until none of `pids` is running; returns the ones still alive.
pub fn wait_gone(pids: &[u32], limit: Duration) -> Vec<u32> {
    let t0 = std::time::Instant::now();
    loop {
        let left: Vec<u32> = pids.iter().copied().filter(|p| alive(*p)).collect();
        if left.is_empty() || t0.elapsed() > limit {
            return left;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub fn open_test_server(pid: u32) -> std::os::windows::io::OwnedHandle {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    };
    // SAFETY: the supervisor still holds the process open. Transfer ownership
    // of the new handle exactly once after checking for failure.
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid);
        assert!(
            !h.is_null(),
            "open test server: {}",
            std::io::Error::last_os_error()
        );
        OwnedHandle::from_raw_handle(h)
    }
}

pub fn crash_test_server(server: std::os::windows::io::OwnedHandle) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
    use windows_sys::Win32::System::Threading::{TerminateProcess, WaitForSingleObject};
    // SAFETY: the owned handle has terminate and synchronize access throughout.
    unsafe {
        let h = server.as_raw_handle();
        assert_ne!(
            TerminateProcess(h, 0xDEAD),
            0,
            "terminate test server: {}",
            std::io::Error::last_os_error()
        );
        assert_eq!(
            WaitForSingleObject(h, 5_000),
            WAIT_OBJECT_0,
            "test server did not exit"
        );
    }
}
