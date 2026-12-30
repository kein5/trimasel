//! Isolation and zero-network checks against a real bundle.
#![cfg(windows)]

mod common;

#[path = "common/snapshot.rs"]
mod snapshot;
use snapshot::snapshot;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use trimasel_conversion::{ConversionEngine, EngineAction, EngineFlavor, Key, ZenzSettings};

fn pipe_names() -> Vec<String> {
    std::fs::read_dir(r"\\.\pipe\")
        .expect("enumerate Windows named pipes")
        .map(|entry| {
            entry
                .expect("read named pipe entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

fn session_visible(endpoint: &str, names: &[String]) -> bool {
    endpoint
        .strip_prefix(r"\\.\pipe\")
        .is_some_and(|session| names.iter().any(|name| name.eq_ignore_ascii_case(session)))
}

#[test]
fn pipe_observation_requires_the_active_session() {
    let endpoint = r"\\.\pipe\trimasel.mozc.example.session";
    assert!(!session_visible(endpoint, &[]));
    assert!(!session_visible(
        endpoint,
        &["trimasel.mozc.other.session".into()]
    ));
    assert!(session_visible(
        endpoint,
        &["TRIMASEL.mozc.example.session".into()]
    ));
}

fn desktop_mozc_dirs() -> Vec<PathBuf> {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
    let profile = PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
    vec![
        local.join("Mozc"),
        profile.join("AppData").join("LocalLow").join("Mozc"),
        profile
            .join("AppData")
            .join("LocalLow")
            .join("Google")
            .join("Google Japanese Input"),
    ]
}

fn key_present(status: u32) -> std::io::Result<bool> {
    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS,
    };
    match status {
        ERROR_SUCCESS => Ok(true),
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(false),
        code => Err(std::io::Error::from_raw_os_error(code as i32)),
    }
}

fn registry_key_exists(key: &str) -> bool {
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW,
    };
    let name: Vec<u16> = key
        .strip_prefix("HKCU\\")
        .unwrap()
        .encode_utf16()
        .chain([0])
        .collect();
    let mut handle = std::ptr::null_mut();
    // SAFETY: name is NUL-terminated and handle is a writable output slot.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            name.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut handle,
        )
    };
    let present = key_present(status).unwrap_or_else(|e| panic!("cannot query {key}: {e}"));
    if present {
        // SAFETY: only a successful open supplies a handle to close.
        assert_eq!(unsafe { RegCloseKey(handle) }, 0);
    }
    present
}

#[test]
fn registry_observation_rejects_access_errors() {
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND,
    };
    assert!(registry_key_exists(r"HKCU\Software"));
    assert!(!key_present(ERROR_FILE_NOT_FOUND).unwrap());
    assert!(!key_present(ERROR_PATH_NOT_FOUND).unwrap());
    assert_eq!(
        key_present(ERROR_ACCESS_DENIED).unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
}

#[test]
#[ignore = "requires TRIMASEL_TEST_MOZKEY_DIR"]
fn desktop_ime_profiles_and_pipes_are_untouched() {
    check_ime_isolation(EngineFlavor::Mozkey, common::mozkey_bundle());
}

#[test]
#[ignore = "requires TRIMASEL_TEST_UPSTREAM_MOZC_DIR"]
fn upstream_desktop_ime_profiles_and_pipes_are_untouched() {
    check_ime_isolation(EngineFlavor::UpstreamMozc, common::upstream_bundle());
}

fn check_ime_isolation(flavor: EngineFlavor, dir: PathBuf) {
    let _g = common::serial();
    let dirs = desktop_mozc_dirs();
    let before: Vec<_> = dirs
        .iter()
        .map(|d| snapshot(d).expect("read desktop IME profile before conversion"))
        .collect();
    let mozc_reg = r"HKCU\Software\Mozc Project";
    let reg_before = registry_key_exists(mozc_reg);
    let pipes_before = pipe_names();

    let profile = common::TestProfile::new("isolation");
    let mut cfg = common::config(flavor, dir, &profile);
    let with_model = cfg.zenz_model.is_some();
    cfg.zenz = ZenzSettings {
        enabled: with_model,
        ..cfg.zenz
    };
    let mut engine = trimasel_mozc::WindowsMozcBackend::windows(cfg);
    engine.start().expect("start");
    let s = engine.create_session().unwrap();
    for c in "kyouhaiitenkidesu".chars() {
        engine.send_key(s, c.into()).unwrap();
    }
    engine.settle_async(s, Duration::from_secs(8)).unwrap();
    // Without live correction, typing alone may leave only a kana composition.
    if !with_model {
        let converted = engine.send_action(s, EngineAction::Convert).unwrap();
        assert!(converted.preedit.focused_segment().is_some());
        let expected = converted.preedit.text();
        assert!(!expected.is_empty());
        let committed = engine.send_key(s, Key::Enter.into()).unwrap();
        assert_eq!(committed.committed.as_deref(), Some(expected.as_str()));
        assert!(committed.is_idle());
    }
    let endpoint = engine.endpoint().unwrap().to_owned();
    assert!(
        endpoint.starts_with(r"\\.\pipe\trimasel.mozc."),
        "{endpoint}"
    );
    profile
        .check_session(engine.server_pid().expect("running server"), &endpoint)
        .unwrap();
    let pipes_during = pipe_names();
    engine.stop();

    assert!(
        session_visible(&endpoint, &pipes_during),
        "active conversion pipe was not observed"
    );
    // Every pipe the bundle created uses TRIMASEL's private names.
    let new_pipes: Vec<_> = pipes_during
        .iter()
        .filter(|p| !pipes_before.contains(p))
        .filter(|p| p.to_ascii_lowercase().contains("mozc"))
        .collect();
    eprintln!("new Mozc-related pipe count: {}", new_pipes.len());
    for p in &new_pipes {
        assert!(p.starts_with("trimasel"), "non-isolated pipe {p}");
    }

    // Desktop IME profiles: unchanged (or still absent).
    for (d, b) in dirs.iter().zip(before) {
        assert!(
            snapshot(d).expect("read desktop IME profile after conversion") == b,
            "{} changed",
            d.display()
        );
    }
    assert_eq!(registry_key_exists(mozc_reg), reg_before);
}

// ---- zero network -----------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Endpoint {
    pid: u32,
    proto: &'static str,
    local: IpAddr,
    remote: Option<IpAddr>,
}

// The endpoint count can change between calls. Retry growth, but never
// interpret a failed observation as a table with zero connections.
fn read_table(mut query: impl FnMut(&mut [u8], &mut u32) -> u32) -> std::io::Result<Vec<u8>> {
    use windows_sys::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
    let mut buf = vec![0u8; 4096];
    for _ in 0..4 {
        let mut size = buf.len() as u32;
        let status = query(&mut buf, &mut size);
        if status == ERROR_INSUFFICIENT_BUFFER && size as usize > buf.len() {
            buf.resize(size as usize, 0);
            continue;
        }
        if status != 0 {
            return Err(std::io::Error::from_raw_os_error(status as i32));
        }
        if !(4..=buf.len()).contains(&(size as usize)) {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        buf.truncate(size as usize);
        return Ok(buf);
    }
    Err(std::io::Error::from_raw_os_error(
        ERROR_INSUFFICIENT_BUFFER as i32,
    ))
}

#[test]
fn endpoint_query_distinguishes_empty_tables_from_failed_observations() {
    use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER};
    let empty = read_table(|buf, size| {
        if buf.len() < 8192 {
            *size = 8192;
            return ERROR_INSUFFICIENT_BUFFER;
        }
        *size = 4;
        buf[..4].copy_from_slice(&0u32.to_ne_bytes());
        0
    })
    .unwrap();
    assert_eq!(empty, [0; 4]);
    let denied = read_table(|_, _| ERROR_ACCESS_DENIED).unwrap_err();
    assert_eq!(denied.raw_os_error(), Some(ERROR_ACCESS_DENIED as i32));
    let short = read_table(|_, size| {
        *size = 3;
        0
    })
    .unwrap_err();
    assert_eq!(short.kind(), std::io::ErrorKind::InvalidData);
    let growing = read_table(|_, size| {
        *size += 1;
        ERROR_INSUFFICIENT_BUFFER
    })
    .unwrap_err();
    assert_eq!(
        growing.raw_os_error(),
        Some(ERROR_INSUFFICIENT_BUFFER as i32)
    );
}

fn tcp_udp_endpoints() -> Vec<Endpoint> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
        MIB_UDP6ROW_OWNER_PID, MIB_UDPROW_OWNER_PID, TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};

    fn table(tcp: bool, af: u16) -> Vec<u8> {
        read_table(|buf, size| {
            let ptr = buf.as_mut_ptr().cast();
            // SAFETY: read_table supplies exactly size writable bytes.
            unsafe {
                if tcp {
                    GetExtendedTcpTable(ptr, size, 0, af as u32, TCP_TABLE_OWNER_PID_ALL, 0)
                } else {
                    GetExtendedUdpTable(ptr, size, 0, af as u32, UDP_TABLE_OWNER_PID, 0)
                }
            }
        })
        .unwrap_or_else(|e| panic!("endpoint table query failed (tcp={tcp}, family={af}): {e}"))
    }

    fn rows<T: Copy>(buf: &[u8]) -> Vec<T> {
        let n = u32::from_ne_bytes(buf[..4].try_into().unwrap()) as usize;
        // Rows start after the 4-byte count, aligned to the row type.
        let offset = std::mem::align_of::<T>().max(4);
        assert!(
            n <= buf.len().saturating_sub(offset) / std::mem::size_of::<T>(),
            "truncated endpoint table"
        );
        (0..n)
            .map(|i| {
                let start = offset + i * std::mem::size_of::<T>();
                let bytes = &buf[start..start + std::mem::size_of::<T>()];
                // SAFETY: `bytes` has exactly size_of::<T>() bytes of a
                // plain-data row; read_unaligned has no alignment needs.
                unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast::<T>()) }
            })
            .collect()
    }

    let v4 = |a: u32| IpAddr::V4(Ipv4Addr::from(u32::from_be(a)));
    let mut out = Vec::new();
    for r in rows::<MIB_TCPROW_OWNER_PID>(&table(true, AF_INET)) {
        out.push(Endpoint {
            pid: r.dwOwningPid,
            proto: "tcp",
            local: v4(r.dwLocalAddr),
            remote: Some(v4(r.dwRemoteAddr)),
        });
    }
    for r in rows::<MIB_TCP6ROW_OWNER_PID>(&table(true, AF_INET6)) {
        out.push(Endpoint {
            pid: r.dwOwningPid,
            proto: "tcp6",
            local: IpAddr::V6(Ipv6Addr::from(r.ucLocalAddr)),
            remote: Some(IpAddr::V6(Ipv6Addr::from(r.ucRemoteAddr))),
        });
    }
    for r in rows::<MIB_UDPROW_OWNER_PID>(&table(false, AF_INET)) {
        out.push(Endpoint {
            pid: r.dwOwningPid,
            proto: "udp",
            local: v4(r.dwLocalAddr),
            remote: None,
        });
    }
    for r in rows::<MIB_UDP6ROW_OWNER_PID>(&table(false, AF_INET6)) {
        out.push(Endpoint {
            pid: r.dwOwningPid,
            proto: "udp6",
            local: IpAddr::V6(Ipv6Addr::from(r.ucLocalAddr)),
            remote: None,
        });
    }
    out
}

fn is_local_only(e: &Endpoint) -> bool {
    let ok = |a: &IpAddr| a.is_loopback() || a.is_unspecified();
    // A UDP socket of any kind would be unexpected; a TCP listener on
    // 0.0.0.0 would also be a finding, so only loopback locals pass.
    e.proto.starts_with("tcp") && e.local.is_loopback() && e.remote.as_ref().is_none_or(ok)
}

#[test]
#[ignore = "requires TRIMASEL_TEST_MOZKEY_DIR"]
fn conversion_makes_no_outbound_connections() {
    check_conversion_network(EngineFlavor::Mozkey, common::mozkey_bundle());
}

#[test]
#[ignore = "requires TRIMASEL_TEST_UPSTREAM_MOZC_DIR"]
fn upstream_conversion_makes_no_outbound_connections() {
    check_conversion_network(EngineFlavor::UpstreamMozc, common::upstream_bundle());
}

fn record_job_endpoints(server: u32, pids: &[u32], rows: Vec<Endpoint>, seen: &mut Vec<Endpoint>) {
    assert!(
        pids.contains(&server),
        "job does not contain the conversion server"
    );
    for endpoint in rows {
        if pids.contains(&endpoint.pid) && !seen.contains(&endpoint) {
            seen.push(endpoint);
        }
    }
}

#[test]
#[should_panic(expected = "job does not contain the conversion server")]
fn a_launcher_alone_cannot_prove_network_coverage() {
    record_job_endpoints(11, &[10], vec![], &mut Vec::new());
}

#[test]
fn network_check_includes_job_children_but_ignores_unrelated_processes() {
    let local = Endpoint {
        pid: 11,
        proto: "tcp",
        local: Ipv4Addr::LOCALHOST.into(),
        remote: Some(Ipv4Addr::LOCALHOST.into()),
    };
    let child = Endpoint {
        pid: 12,
        proto: "udp6",
        local: Ipv6Addr::LOCALHOST.into(),
        remote: None,
    };
    let mut seen = Vec::new();
    record_job_endpoints(
        11,
        &[11, 12],
        vec![
            local.clone(),
            child.clone(),
            Endpoint {
                pid: 13,
                ..child.clone()
            },
        ],
        &mut seen,
    );
    record_job_endpoints(11, &[11, 12], vec![local.clone()], &mut seen);
    assert!(is_local_only(&local));
    assert!(!is_local_only(&child));
    assert_eq!(seen, [local, child]);
}

fn check_conversion_network(flavor: EngineFlavor, dir: PathBuf) {
    let _g = common::serial();
    let profile = common::TestProfile::new("network");
    let mut cfg = common::config(flavor, dir, &profile);
    let with_model = cfg.zenz_model.is_some();
    cfg.zenz = ZenzSettings {
        enabled: with_model,
        ..cfg.zenz
    };
    let mut engine = trimasel_mozc::WindowsMozcBackend::windows(cfg);
    engine.start().expect("start");
    let server = engine.server_pid().expect("running server");
    let watched = Mutex::new(engine.supervised_pids());
    let seen = Mutex::new(Vec::new());
    let sample = |job: &[u32]| {
        let rows = tcp_udp_endpoints();
        record_job_endpoints(server, job, rows, &mut seen.lock().unwrap());
    };

    // Dropping the sender also stops the observer if a conversion assertion fails.
    let polls = std::thread::scope(|scope| {
        let (stop, done) = mpsc::channel::<()>();
        let pids = &watched;
        let watcher = scope.spawn(move || {
            let mut polls = 0u64;
            loop {
                let job = pids.lock().unwrap().clone();
                sample(&job);
                polls += 1;
                if done.recv_timeout(Duration::from_millis(20))
                    != Err(mpsc::RecvTimeoutError::Timeout)
                {
                    return polls;
                }
            }
        });
        let s = engine.create_session().unwrap();
        for (pre, text) in [("今日は", "tenkidesu"), ("淹れたてのお茶が", "atsui")] {
            *watched.lock().unwrap() = engine.supervised_pids();
            engine.set_context(s, pre, "").unwrap();
            for c in text.chars() {
                engine.send_key(s, c.into()).unwrap();
                *watched.lock().unwrap() = engine.supervised_pids();
            }
            if !with_model {
                let state = engine
                    .send_action(s, trimasel_conversion::EngineAction::Convert)
                    .unwrap();
                assert!(state.preedit.focused_segment().is_some());
            }
            let t0 = std::time::Instant::now();
            while engine.next_async_delay(s).is_some() && t0.elapsed() < Duration::from_secs(8) {
                *watched.lock().unwrap() = engine.supervised_pids();
                engine.settle_async(s, Duration::from_millis(100)).unwrap();
                std::thread::sleep(Duration::from_millis(30));
            }
            // Fast conversions can fall entirely between two background polls.
            sample(&engine.supervised_pids());
            let state = engine
                .send_key(s, trimasel_conversion::Key::Enter.into())
                .unwrap();
            assert!(state.committed.is_some_and(|s| !s.is_empty()));
        }
        std::thread::sleep(Duration::from_millis(200));
        drop(stop);
        watcher.join().unwrap()
    });
    engine.stop();

    let seen = seen.into_inner().unwrap();
    eprintln!(
        "background server polls: {polls}, distinct endpoints of job processes: {}",
        seen.len()
    );
    let external: Vec<_> = seen.iter().filter(|e| !is_local_only(e)).collect();
    assert!(external.is_empty(), "non-loopback endpoints: {external:?}");
}
