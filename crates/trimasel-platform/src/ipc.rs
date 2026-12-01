//! Request/response transport for the Mozc session IPC.

use std::fmt;
use std::time::Duration;

/// Errors from one IPC round trip.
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
