//! Low-integrity profile folder and a per-user single-instance lock.

use std::io;
use std::path::Path;

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HLOCAL, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1, SE_FILE_OBJECT,
    SetNamedSecurityInfoW,
};
use windows_sys::Win32::Security::{
    ACL, GetSecurityDescriptorSacl, LABEL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
};
use windows_sys::Win32::System::Threading::CreateMutexW;

use super::handle::OwnedHandle;
use super::wide;

/// Creates `dir` (and parents) and gives it a Low mandatory integrity label
/// that new files and folders inside inherit.
///
/// `mozc_server.exe` runs at Low integrity (Mozc's `WinSandbox`), so it can
/// write only to folders with a Low label (V2 test T8). Only `dir` itself is
/// relabeled; its parents keep their labels.
pub fn ensure_low_integrity_dir(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    // Mandatory label: Low (LW), no-write-up (NW), inherited by objects
    // (OI) and containers (CI).
    let sddl = wide("S:(ML;OICI;NW;;;LW)");
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `sddl` is NUL-terminated; `sd` receives a LocalAlloc'd buffer
    // freed below.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let result = (|| {
        let mut present = 0;
        let mut defaulted = 0;
        let mut sacl: *mut ACL = std::ptr::null_mut();
        // SAFETY: `sd` is a valid security descriptor from the call above.
        if unsafe { GetSecurityDescriptorSacl(sd, &mut present, &mut sacl, &mut defaulted) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let path = wide(dir.as_os_str());
        // SAFETY: `path` is NUL-terminated; `sacl` points into `sd`, which
        // is alive for this call.
        let status = unsafe {
            SetNamedSecurityInfoW(
                path.as_ptr(),
                SE_FILE_OBJECT,
                LABEL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
                sacl,
            )
        };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        Ok(())
    })();
    // SAFETY: `sd` was allocated by ConvertStringSecurityDescriptor...W.
    unsafe {
        LocalFree(sd as HLOCAL);
    }
    result
}

/// Holds a named mutex for as long as it lives. A second holder in the same
/// Windows session gets `None`.
///
/// TRIMASEL's isolated pipe name is fixed per Windows user, so only one
/// conversion server per user can run (V3 decision 6). The app takes this
/// lock before starting its server.
#[derive(Debug)]
pub struct SingleInstanceLock {
    _mutex: OwnedHandle,
}

impl SingleInstanceLock {
    /// Default lock name for TRIMASEL's conversion server.
    pub const DEFAULT_NAME: &'static str = r"Local\TRIMASEL.instance";

    pub fn acquire(name: &str) -> io::Result<Option<Self>> {
        let name = wide(name);
        // SAFETY: `name` is NUL-terminated; null attributes.
        let h = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        // SAFETY: reads the thread's last error right after CreateMutexW.
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let mutex = OwnedHandle::new(h).ok_or_else(io::Error::last_os_error)?;
        if already {
            return Ok(None);
        }
        Ok(Some(Self { _mutex: mutex }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_lock_is_refused_until_first_is_dropped() {
        let name = format!(r"Local\TRIMASEL.test.{}", std::process::id());
        let first = SingleInstanceLock::acquire(&name).unwrap();
        assert!(first.is_some());
        assert!(SingleInstanceLock::acquire(&name).unwrap().is_none());
        drop(first);
        assert!(SingleInstanceLock::acquire(&name).unwrap().is_some());
    }

    #[test]
    fn low_integrity_label_is_applied() {
        let dir = std::env::temp_dir().join(format!("trimasel-low-{}", std::process::id()));
        ensure_low_integrity_dir(&dir).unwrap();
        let out = std::process::Command::new("icacls")
            .arg(&dir)
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.contains("S-1-16-4096") || text.contains("Low"),
            "{text}"
        );
    }
}
