//! Unix adapters available for a future Linux build (design Section 4.7).
//!
//! Mozc on Linux serves its session IPC on an abstract Unix domain socket.
//! [`UnixSocketTransport`] is compiled on Unix targets but has not been
//! tested against a Linux Mozc server yet. TRIMASEL's local protocol uses
//! [`UnixSocketListener`] and [`UnixSocketStream`] on a socket file in a
//! folder only the current user can open. A Linux `ProcessSupervisor`
//! (`PR_SET_PDEATHSIG`, process groups, or pidfd) and a Linux `TextEmitter`
//! (X11, Wayland, or uinput) are not implemented yet.

use std::io::{self, Read, Write};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::ipc::{IpcListener, IpcStream, IpcTransport, TransportError};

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

/// Default local-protocol socket for the current user:
/// `$XDG_RUNTIME_DIR/trimasel/ipc-v1.sock`.
///
/// `$XDG_RUNTIME_DIR` is private to the user, and the `trimasel` folder is
/// created with mode `0700`.
pub fn local_protocol_endpoint() -> io::Result<String> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "XDG_RUNTIME_DIR is not set"))?;
    let path = runtime.join("trimasel").join("ipc-v1.sock");
    path.into_os_string()
        .into_string()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "socket path is not UTF-8"))
}

/// One connected local-protocol stream over a Unix domain socket.
#[derive(Debug)]
pub struct UnixSocketStream(UnixStream);

impl UnixSocketStream {
    /// Connects to a listening [`UnixSocketListener`].
    pub fn connect(endpoint: &str) -> Result<Self, TransportError> {
        UnixStream::connect(endpoint)
            .map(Self)
            .map_err(|e| io_err(e, "connect"))
    }
}

impl Read for UnixSocketStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Write for UnixSocketStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl IpcStream for UnixSocketStream {
    fn try_clone(&self) -> io::Result<Self> {
        self.0.try_clone().map(Self)
    }

    fn shutdown(&self) {
        // Shutting down the socket (not just this descriptor) wakes a read
        // blocked on any clone.
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}

/// Local-protocol listener on a Unix domain socket file.
///
/// The parent folder is created with mode `0700` and the socket file gets
/// mode `0600`, so only the current user can connect. The socket file is
/// removed when the listener is dropped.
#[derive(Debug)]
pub struct UnixSocketListener {
    listener: UnixListener,
    path: PathBuf,
    endpoint: String,
    closed: AtomicBool,
}

impl UnixSocketListener {
    /// Binds `endpoint`. Fails with [`TransportError::AddressInUse`] when
    /// another listener answers on it; a stale socket file left by a crashed
    /// process is replaced.
    pub fn bind(endpoint: &str) -> Result<Self, TransportError> {
        let path = PathBuf::from(endpoint);
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            create_private_dir(parent).map_err(|e| io_err(e, "create socket folder"))?;
        }
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_socket() => {
                if UnixStream::connect(&path).is_ok() {
                    return Err(TransportError::AddressInUse);
                }
                std::fs::remove_file(&path).map_err(|e| io_err(e, "remove stale socket"))?;
            }
            Ok(_) => return Err(TransportError::AddressInUse),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(io_err(e, "stat socket")),
        }
        let listener = UnixListener::bind(&path).map_err(|e| match e.kind() {
            io::ErrorKind::AddrInUse => TransportError::AddressInUse,
            _ => io_err(e, "bind"),
        })?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| io_err(e, "chmod socket"))?;
        Ok(Self {
            listener,
            path,
            endpoint: endpoint.to_owned(),
            closed: AtomicBool::new(false),
        })
    }
}

/// Creates `dir` with mode `0700` when it does not exist yet. An existing
/// folder keeps its mode (for example a shared test folder).
fn create_private_dir(dir: &Path) -> io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

impl IpcListener for UnixSocketListener {
    type Stream = UnixSocketStream;

    fn endpoint(&self) -> &str {
        &self.endpoint
    }

    fn accept(&self) -> Result<UnixSocketStream, TransportError> {
        loop {
            if self.closed.load(Ordering::SeqCst) {
                return Err(TransportError::Closed);
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if self.closed.load(Ordering::SeqCst) {
                        return Err(TransportError::Closed);
                    }
                    return Ok(UnixSocketStream(stream));
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(io_err(e, "accept")),
            }
        }
    }

    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        // Wake a blocked accept with a throwaway connection.
        let _ = UnixStream::connect(&self.path);
    }
}

impl Drop for UnixSocketListener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(target_os = "linux")]
impl UnixSocketStream {
    /// Check the connecting process before sending the review greeting.
    pub fn same_user(&self) -> bool {
        use std::os::fd::AsRawFd;
        let mut peer = libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        };
        let mut len = std::mem::size_of_val(&peer) as libc::socklen_t;
        // SAFETY: the socket is live and both output pointers refer to
        // writable storage of the size specified by len.
        unsafe {
            libc::getsockopt(
                self.0.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                std::ptr::from_mut(&mut peer).cast(),
                &mut len,
            ) == 0
                && len as usize == std::mem::size_of_val(&peer)
                && peer.uid == libc::geteuid()
        }
    }
}

#[cfg(target_os = "linux")]
pub fn bind_review(runtime: &Path) -> io::Result<UnixSocketListener> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    if !runtime.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let dir = runtime.join("trimasel");
    match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let meta = dir.symlink_metadata()?;
    // SAFETY: geteuid takes no arguments.
    if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o777 != 0o700 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let path = dir.join("astarot.sock");
    UnixSocketListener::bind(path.to_str().ok_or(io::ErrorKind::InvalidInput)?)
        .map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn temp_endpoint(name: &str) -> (PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("trimasel-ut-{}-{name}", std::process::id()));
        let sock = dir.join("ipc.sock");
        (dir, sock.to_str().unwrap().to_owned())
    }

    #[test]
    fn stream_round_trip_and_private_modes() {
        let (dir, endpoint) = temp_endpoint("rt");
        let listener = UnixSocketListener::bind(&endpoint).unwrap();
        let mode = std::fs::metadata(&endpoint).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let dir_mode = std::fs::metadata(&dir).unwrap().permissions().mode();
        assert_eq!(dir_mode & 0o777, 0o700);

        let mut client = UnixSocketStream::connect(&endpoint).unwrap();
        let mut server = listener.accept().unwrap();
        client.write_all(b"ping\n").unwrap();
        let mut buf = [0u8; 5];
        server.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"ping\n");
        drop(listener);
        assert!(!Path::new(&endpoint).exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn second_listener_is_refused_and_stale_socket_is_replaced() {
        let (dir, endpoint) = temp_endpoint("dup");
        let first = UnixSocketListener::bind(&endpoint).unwrap();
        assert_eq!(
            UnixSocketListener::bind(&endpoint).unwrap_err(),
            TransportError::AddressInUse
        );
        drop(first);
        // A crashed server leaves its socket file behind with nobody
        // listening (std's listener does not remove the file on drop).
        drop(UnixListener::bind(&endpoint).unwrap());
        assert!(Path::new(&endpoint).exists());
        let _ = UnixSocketListener::bind(&endpoint).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn close_wakes_accept_and_shutdown_wakes_read() {
        let (dir, endpoint) = temp_endpoint("close");
        let listener = Arc::new(UnixSocketListener::bind(&endpoint).unwrap());
        let l2 = Arc::clone(&listener);
        let acceptor = std::thread::spawn(move || l2.accept());
        std::thread::sleep(Duration::from_millis(50));
        listener.close();
        assert_eq!(
            acceptor.join().unwrap().unwrap_err(),
            TransportError::Closed
        );

        let listener = UnixSocketListener::bind(&format!("{endpoint}2")).unwrap();
        let _client = UnixSocketStream::connect(listener.endpoint()).unwrap();
        let server = listener.accept().unwrap();
        let mut reader = server.try_clone().unwrap();
        let blocked = std::thread::spawn(move || reader.read(&mut [0u8; 8]).unwrap());
        std::thread::sleep(Duration::from_millis(50));
        server.shutdown();
        assert_eq!(blocked.join().unwrap(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_socket_is_not_found() {
        assert_eq!(
            UnixSocketStream::connect("/nonexistent/trimasel/ipc.sock").unwrap_err(),
            TransportError::NotFound
        );
    }
}
