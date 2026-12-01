//! Windows v1 adapters: Named Pipe transport, Job Object supervision,
//! Low-integrity profile folder, a per-user single-instance lock, the
//! `SendInput` text emitter for Generic mode, and the WinHTTP downloader for
//! optional models.

mod download;
mod handle;
mod job;
mod pipe;
mod security;
mod send_input;

pub use download::WinHttpDownloader;
pub use job::JobObjectSupervisor;
pub use pipe::NamedPipeTransport;
pub use security::{SingleInstanceLock, ensure_low_integrity_dir};
pub use send_input::Win32SendInputEmitter;

/// Encodes `s` as a NUL-terminated UTF-16 string.
pub(crate) fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// Last OS error code as `i32`.
pub(crate) fn last_error() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(-1)
}
