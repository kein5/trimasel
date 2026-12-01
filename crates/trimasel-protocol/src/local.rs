//! The local endpoint on this platform: a Windows Named Pipe
//! (`\\.\pipe\trimasel-ipc-v1-<user-sid>`, current-user DACL, D3) or a Unix
//! domain socket (`$XDG_RUNTIME_DIR/trimasel/ipc-v1.sock`).

use std::io;
use std::time::Duration;

use trimasel_platform::TransportError;

#[cfg(windows)]
pub type LocalListener = trimasel_platform::windows::NamedPipeListener;
#[cfg(windows)]
pub type LocalStream = trimasel_platform::windows::NamedPipeStream;
#[cfg(unix)]
pub type LocalListener = trimasel_platform::unix::UnixSocketListener;
#[cfg(unix)]
pub type LocalStream = trimasel_platform::unix::UnixSocketStream;

/// The endpoint for the current user.
pub fn default_endpoint() -> io::Result<String> {
    #[cfg(windows)]
    {
        trimasel_platform::windows::local_protocol_endpoint()
    }
    #[cfg(unix)]
    {
        trimasel_platform::unix::local_protocol_endpoint()
    }
}

/// Starts listening on `endpoint`.
pub fn bind(endpoint: &str) -> Result<LocalListener, TransportError> {
    LocalListener::bind(endpoint)
}

/// Connects to `endpoint`, waiting up to `timeout` while the server is busy
/// (Windows). On Windows the client refuses an endpoint owned by another
/// user.
pub fn connect(endpoint: &str, timeout: Duration) -> Result<LocalStream, TransportError> {
    #[cfg(windows)]
    {
        LocalStream::connect(endpoint, timeout)
    }
    #[cfg(unix)]
    {
        let _ = timeout;
        LocalStream::connect(endpoint)
    }
}
