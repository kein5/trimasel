//! IPC boundaries: the request/response transport for the Mozc session IPC
//! ([`IpcTransport`]) and the connection-oriented endpoint of TRIMASEL's
//! local protocol ([`IpcListener`] and [`IpcStream`], design Section 4.5).

use std::fmt;
use std::io;
use std::time::Duration;

/// Errors from the IPC transports and endpoints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransportError {
    /// No server listens on the endpoint.
    NotFound,
    /// The server did not accept or answer within the time limit.
    Timeout,
    /// The endpoint is served by a different process than expected, for
    /// example a desktop IME or another copy of the bundle.
    WrongServer { expected: u32, actual: u32 },
    /// Any other I/O failure (OS error code and context).
    Io { code: i32, context: &'static str },
    /// Another process already serves the endpoint, for example a second
    /// copy of TRIMASEL.
    AddressInUse,
    /// The endpoint exists but belongs to another user, so a client refuses
    /// to send text to it.
    UntrustedServer,
    /// The listener was closed.
    Closed,
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("IPC endpoint not found"),
            Self::Timeout => f.write_str("IPC round trip timed out"),
            Self::WrongServer { expected, actual } => write!(
                f,
                "IPC endpoint served by process {actual}, expected {expected}"
            ),
            Self::Io { code, context } => write!(f, "IPC I/O error {code} in {context}"),
            Self::AddressInUse => f.write_str("IPC endpoint is already served by another process"),
            Self::UntrustedServer => f.write_str("IPC endpoint belongs to another user"),
            Self::Closed => f.write_str("IPC listener closed"),
        }
    }
}

impl std::error::Error for TransportError {}

/// One request/response exchange per call, as Mozc's own clients do: open
/// the endpoint, write the request, read the whole response, close.
pub trait IpcTransport: Send + Sync {
    /// Sends `request` to `endpoint` and returns the response bytes.
    ///
    /// When `expected_server_pid` is set, the transport checks the process
    /// that owns the endpoint before sending anything, so text typed into
    /// TRIMASEL never reaches another process that happens to use the name.
    fn round_trip(
        &self,
        endpoint: &str,
        request: &[u8],
        expected_server_pid: Option<u32>,
        timeout: Duration,
    ) -> Result<Vec<u8>, TransportError>;
}

/// One connected, two-way byte stream of TRIMASEL's local protocol.
///
/// The stream carries bytes only; message framing lives in the
/// OS-independent protocol crate, so a Windows Named Pipe and a Unix domain
/// socket are interchangeable (design Section 4.7).
pub trait IpcStream: io::Read + io::Write + Send + fmt::Debug + Sized + 'static {
    /// Another handle to the same connection, so one thread can read while
    /// another writes.
    fn try_clone(&self) -> io::Result<Self>;

    /// Ends the connection for every handle in this process: blocked and
    /// later reads on any clone return end of stream (`Ok(0)`), and later
    /// writes fail. The other end sees the end of the stream once every
    /// handle of the connection is dropped (on Unix, right away).
    fn shutdown(&self);
}

/// Server side of TRIMASEL's local protocol endpoint.
pub trait IpcListener: Send + Sync + fmt::Debug + 'static {
    type Stream: IpcStream;

    /// The endpoint clients connect to (pipe name or socket path).
    fn endpoint(&self) -> &str;

    /// Waits for the next client. Returns [`TransportError::Closed`] once
    /// [`IpcListener::close`] has been called.
    fn accept(&self) -> Result<Self::Stream, TransportError>;

    /// Stops accepting clients. A blocked [`IpcListener::accept`] returns.
    /// Connections already accepted stay open.
    fn close(&self);
}
