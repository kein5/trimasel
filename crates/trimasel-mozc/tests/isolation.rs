//! Isolation and zero-network checks against a real bundle.
#![cfg(windows)]

mod common;

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use trimasel_conversion::{ConversionEngine, EngineFlavor, ZenzSettings};

/// Recursive listing (relative path -> size and modification time), or
/// `None` when the folder does not exist.
fn snapshot(dir: &Path) -> Option<BTreeMap<PathBuf, (u64, Option<SystemTime>)>> {
    if !dir.exists() {
        return None;
    }
    let mut map = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                stack.push(p.clone());
            }
            let rel = p.strip_prefix(dir).unwrap().to_path_buf();
            map.insert(rel, (m.len(), m.modified().ok()));
        }
    }
    Some(map)
}

fn pipe_names() -> Vec<String> {
    std::fs::read_dir(r"\\.\pipe\")
        .map(|it| {
            it.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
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

fn registry_key_exists(key: &str) -> bool {
    std::process::Command::new("reg")
        .args(["query", key])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[test]
fn desktop_ime_profiles_and_pipes_are_untouched() {
    let _g = common::serial();
    let Some(dir) = common::mozkey_bundle() else {
        return;
    };
    let dirs = desktop_mozc_dirs();
    let before: Vec<_> = dirs.iter().map(|d| snapshot(d)).collect();
    let mozc_reg = r"HKCU\Software\Mozc Project";
    let reg_before = registry_key_exists(mozc_reg);
    let pipes_before = pipe_names();

    let profile = common::TestProfile::new("isolation");
    let mut cfg = common::config(EngineFlavor::Mozkey, dir.clone(), &profile);
    cfg.zenz = ZenzSettings {
        enabled: dir.join("models").is_dir(),
        ..ZenzSettings::default()
    };
    let mut engine = trimasel_mozc::WindowsMozcBackend::windows(cfg);
    engine.start().expect("start");
    let endpoint = engine.endpoint().unwrap().to_owned();
    assert!(
        endpoint.starts_with(r"\\.\pipe\trimasel.mozc."),
        "{endpoint}"
    );
    let s = engine.create_session().unwrap();
    for c in "kyouhaiitenkidesu".chars() {
        engine.send_key(s, c.into()).unwrap();
    }
    engine.settle_async(s, Duration::from_secs(8)).unwrap();
    let pipes_during = pipe_names();
    engine.stop();

    // Every pipe the bundle created uses TRIMASEL's private names.
    let new_pipes: Vec<_> = pipes_during
        .iter()
        .filter(|p| !pipes_before.contains(p))
        .filter(|p| p.to_ascii_lowercase().contains("mozc"))
        .collect();
    eprintln!("new Mozc-related pipes: {new_pipes:?}");
    for p in &new_pipes {
        assert!(p.starts_with("trimasel"), "non-isolated pipe {p}");
    }
    // The isolated profile was used.
    assert!(profile.0.join("session.ipc").exists() || profile.0.exists());

    // Desktop IME profiles: unchanged (or still absent).
    for (d, b) in dirs.iter().zip(before) {
        assert_eq!(snapshot(d), b, "{} changed", d.display());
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

fn tcp_udp_endpoints() -> Vec<Endpoint> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
        MIB_UDP6ROW_OWNER_PID, MIB_UDPROW_OWNER_PID, TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};

    fn table(tcp: bool, af: u16) -> Vec<u8> {
        let mut size = 0u32;
        let call = |buf: *mut core::ffi::c_void, size: &mut u32| -> u32 {
            // SAFETY: `buf` is null or points to `size` writable bytes.
            unsafe {
                if tcp {
                    GetExtendedTcpTable(buf, size, 0, af as u32, TCP_TABLE_OWNER_PID_ALL, 0)
                } else {
                    GetExtendedUdpTable(buf, size, 0, af as u32, UDP_TABLE_OWNER_PID, 0)
                }
            }
        };
        call(std::ptr::null_mut(), &mut size);
        let mut buf = vec![0u8; size as usize + 4096];
        let mut size = buf.len() as u32;
        if call(buf.as_mut_ptr().cast(), &mut size) != 0 {
            return Vec::new();
        }
        buf.truncate(size as usize);
        buf
    }

    fn rows<T: Copy>(buf: &[u8]) -> Vec<T> {
        if buf.len() < 4 {
            return Vec::new();
        }
        let n = u32::from_ne_bytes(buf[..4].try_into().unwrap()) as usize;
        // Rows start after the 4-byte count, aligned to the row type.
        let offset = std::mem::align_of::<T>().max(4);
        (0..n)
            .filter_map(|i| {
                let start = offset + i * std::mem::size_of::<T>();
                let bytes = buf.get(start..start + std::mem::size_of::<T>())?;
                // SAFETY: `bytes` has exactly size_of::<T>() bytes of a
                // plain-data row; read_unaligned has no alignment needs.
                Some(unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast::<T>()) })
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
fn conversion_makes_no_outbound_connections() {
    let _g = common::serial();
    let Some(dir) = common::mozkey_bundle() else {
        return;
    };
    let watched: Arc<Mutex<Vec<u32>>> = Arc::default();
    let seen: Arc<Mutex<Vec<Endpoint>>> = Arc::default();
    let stop = Arc::new(AtomicBool::new(false));
    let polls = Arc::new(Mutex::new(0u64));
    let watcher = {
        let (watched, seen, stop, polls) =
            (watched.clone(), seen.clone(), stop.clone(), polls.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let pids = watched.lock().unwrap().clone();
                for e in tcp_udp_endpoints() {
                    if pids.contains(&e.pid) {
                        let mut s = seen.lock().unwrap();
                        if !s.contains(&e) {
                            s.push(e);
                        }
                    }
                }
                *polls.lock().unwrap() += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
        })
    };

    let profile = common::TestProfile::new("network");
    let mut cfg = common::config(EngineFlavor::Mozkey, dir.clone(), &profile);
    cfg.zenz = ZenzSettings {
        enabled: dir.join("models").is_dir(),
        ..ZenzSettings::default()
    };
    let mut engine = trimasel_mozc::WindowsMozcBackend::windows(cfg);
    engine.start().expect("start");
    let s = engine.create_session().unwrap();
    for (pre, text) in [("今日は", "tenkidesu"), ("淹れたてのお茶が", "atsui")] {
        *watched.lock().unwrap() = engine.supervised_pids();
        engine.set_context(s, pre, "").unwrap();
        for c in text.chars() {
            engine.send_key(s, c.into()).unwrap();
            *watched.lock().unwrap() = engine.supervised_pids();
        }
        let t0 = std::time::Instant::now();
        while engine.next_async_delay(s).is_some() && t0.elapsed() < Duration::from_secs(8) {
            *watched.lock().unwrap() = engine.supervised_pids();
            engine.settle_async(s, Duration::from_millis(100)).unwrap();
            std::thread::sleep(Duration::from_millis(30));
        }
        engine
            .send_key(s, trimasel_conversion::Key::Enter.into())
            .unwrap();
    }
    std::thread::sleep(Duration::from_millis(200));
    engine.stop();
    stop.store(true, Ordering::SeqCst);
    watcher.join().unwrap();

    let seen = seen.lock().unwrap();
    eprintln!(
        "polls: {}, endpoints of job processes: {seen:#?}",
        polls.lock().unwrap()
    );
    let external: Vec<_> = seen.iter().filter(|e| !is_local_only(e)).collect();
    assert!(external.is_empty(), "non-loopback endpoints: {external:?}");
}
