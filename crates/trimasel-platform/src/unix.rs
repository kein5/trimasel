//! Unix adapters available for a future Linux build (design Section 4.7).
//!
//! Mozc on Linux serves its session IPC on an abstract Unix domain socket.
//! This transport is compiled on Unix targets but has not been tested
//! against a Linux Mozc server yet. A Linux `ProcessSupervisor`
//! (`PR_SET_PDEATHSIG`, process groups, or pidfd) and a Linux `TextEmitter`
//! (X11, Wayland, or uinput) are not implemented yet.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use crate::ipc::{IpcTransport, TransportError};

/// One connection per round trip over a Unix domain socket path.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnixSocketTransport;

fn io_err(e: std::io::Error, context: &'static str) -> TransportError {
    match e.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused => {
            TransportError::NotFound
        }
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => TransportError::Timeout,
        _ => TransportError::Io {
            code: e.raw_os_error().unwrap_or(-1),
            context,
        },
    }
}

impl IpcTransport for UnixSocketTransport {
    fn round_trip(
        &self,
        endpoint: &str,
        request: &[u8],
        _expected_server_pid: Option<u32>,
        timeout: Duration,
    ) -> Result<Vec<u8>, TransportError> {
        let mut stream = UnixStream::connect(endpoint).map_err(|e| io_err(e, "connect"))?;
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|e| io_err(e, "set_read_timeout"))?;
        stream
            .set_write_timeout(Some(timeout))
            .map_err(|e| io_err(e, "set_write_timeout"))?;
        stream.write_all(request).map_err(|e| io_err(e, "write"))?;
        stream
            .shutdown(std::net::Shutdown::Write)
            .map_err(|e| io_err(e, "shutdown"))?;
        let mut response = Vec::new();
        stream
            .read_to_end(&mut response)
            .map_err(|e| io_err(e, "read"))?;
        Ok(response)
    }
}
