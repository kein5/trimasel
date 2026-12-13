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
//! When a variable is not set, the test prints `SKIPPED` and returns.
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

pub fn bundle(var: &str) -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os(var)?);
    assert!(
        dir.join("mozc_server.exe").is_file(),
        "{var}={} has no mozc_server.exe",
        dir.display()
    );
    Some(dir)
}

pub fn mozkey_bundle() -> Option<PathBuf> {
    let b = bundle("TRIMASEL_TEST_MOZKEY_DIR");
    if b.is_none() {
        eprintln!("SKIPPED: TRIMASEL_TEST_MOZKEY_DIR is not set");
    }
    b
}

pub fn upstream_bundle() -> Option<PathBuf> {
    let b = bundle("TRIMASEL_TEST_UPSTREAM_MOZC_DIR");
    if b.is_none() {
        eprintln!("SKIPPED: TRIMASEL_TEST_UPSTREAM_MOZC_DIR is not set");
    }
    b
}

/// A fresh profile folder under `%LOCALAPPDATA%\trimasel-test\<name>`,
/// deleted when dropped.
pub struct TestProfile(pub PathBuf);

impl TestProfile {
    pub fn new(name: &str) -> Self {
        let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA"))
            .join("trimasel-test")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        Self(base.join("profile").join("mozc"))
    }
}

impl Drop for TestProfile {
    fn drop(&mut self) {
        if let Some(root) = self.0.parent().and_then(|p| p.parent()) {
            let _ = std::fs::remove_dir_all(root);
        }
    }
}

pub fn config(flavor: EngineFlavor, dir: PathBuf, profile: &TestProfile) -> MozcBackendConfig {
    let mut c = MozcBackendConfig::new(flavor, dir, profile.0.clone());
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
    // Deterministic results: no learning between test cases.
    c.zenz = ZenzSettings {
        history: trimasel_conversion::HistoryMode::Off,
        ..Default::default()
    };
    c.request_timeout = Duration::from_secs(5);
    c
}

pub fn backend(flavor: EngineFlavor, dir: PathBuf, profile: &TestProfile) -> WindowsMozcBackend {
    WindowsMozcBackend::windows(config(flavor, dir, profile))
}

/// Names of running processes by PID (Toolhelp snapshot through `tasklist`
/// would be locale dependent, so this uses the process image path).
pub fn alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: plain Win32 calls; the handle is closed before returning.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code);
        CloseHandle(h);
        ok != 0 && code == STILL_ACTIVE as u32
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

/// Full image path of a running process.
pub fn image_path(pid: u32) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    let mut buf = vec![0u16; 32768];
    let mut len = buf.len() as u32;
    // SAFETY: plain Win32 calls; `buf` and `len` are valid; the handle is
    // closed before returning.
    let ok = unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        ok
    };
    (ok != 0).then(|| PathBuf::from(std::ffi::OsString::from_wide(&buf[..len as usize])))
}

pub fn terminate(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    // SAFETY: plain Win32 calls; the handle is closed before returning.
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if h.is_null() {
            return false;
        }
        let ok = TerminateProcess(h, 0xDEAD);
        CloseHandle(h);
        ok != 0
    }
}
