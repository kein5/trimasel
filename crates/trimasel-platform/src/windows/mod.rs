//! Windows v1 adapters: Named Pipe transport for the Mozc session IPC, the
//! current-user Named Pipe endpoint of TRIMASEL's local protocol, Job Object
//! supervision, Low-integrity profile folder, a per-user single-instance
//! lock, the `SendInput` text emitter for Generic mode, and the WinHTTP
//! downloader for optional models.

mod download;
mod handle;
mod job;
mod local_pipe;
pub use local_pipe::ReviewNonce;
mod pipe;
mod security;
mod send_input;

pub use download::WinHttpDownloader;
pub use job::JobObjectSupervisor;
pub use local_pipe::{
    LOCAL_PIPE_PREFIX, NamedPipeListener, NamedPipeStream, current_user_sid,
    local_protocol_endpoint,
};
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

/// Shows a startup failure before the overlay can display messages.
pub fn show_startup_error(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let title = wide("TRIMASEL");
    let text = wide(message);
    // SAFETY: Both NUL-terminated buffers live until the dialog closes.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
