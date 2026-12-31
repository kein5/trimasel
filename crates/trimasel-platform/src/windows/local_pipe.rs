//! The Windows endpoint of TRIMASEL's local protocol (design Section 4.5,
//! D3): a byte-mode Named Pipe `\\.\pipe\trimasel-ipc-v1-<user-sid>` that
//! only the current user can open.
//!
//! - Every pipe instance carries the security descriptor
//!   `O:<user-sid>D:P(A;;GA;;;<user-sid>)`: owned by the current user, with a
//!   protected DACL that grants access to the current user only. Remote
//!   clients are rejected (`PIPE_REJECT_REMOTE_CLIENTS`).
//! - The first instance is created with `FILE_FLAG_FIRST_PIPE_INSTANCE`, so
//!   binding fails instead of joining a pipe that another process (another
//!   copy of TRIMASEL, or a squatter) already created under the name. One
//!   unconnected instance is always waiting while the listener lives, so the
//!   name stays reserved between clients.
//! - Clients open the pipe at `SECURITY_IDENTIFICATION` level, so the server
//!   cannot act as the client, and refuse a pipe whose owner is not the
//!   current user.
//! - All I/O is overlapped. Every wait also watches a shutdown event, so
//!   [`IpcStream::shutdown`] wakes a blocked read or write on any thread.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_PIPE_CONNECTED,
    ERROR_PIPE_NOT_CONNECTED, HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
    SDDL_REVISION_1, SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::{
    EqualSid, GetTokenInformation, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX, ReadFile,
    SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, WriteFile,
};
use windows_sys::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, INFINITE, OpenProcessToken, SetEvent, WaitForMultipleObjects,
    WaitForSingleObject,
};
use windows_sys::core::{BOOL, PWSTR};

use super::handle::OwnedHandle;
use super::pipe::cancel_and_drain;
use super::{SingleInstanceLock, last_error, wide};
use crate::ipc::{IpcListener, IpcStream, TransportError};

/// Pipe name prefix; the current user's SID follows (D3).
pub const LOCAL_PIPE_PREFIX: &str = r"\\.\pipe\trimasel-ipc-v1-";

/// Pipe buffer size in each direction.
const BUFFER: u32 = 64 * 1024;

fn io_error(context: &'static str) -> impl Fn(io::Error) -> TransportError {
    move |e| TransportError::Io {
        code: e.raw_os_error().unwrap_or(-1),
        context,
    }
}

fn os(context: &'static str) -> TransportError {
    TransportError::Io {
        code: last_error(),
        context,
    }
}

/// Reads a NUL-terminated UTF-16 string.
///
/// # Safety
///
/// `p` must point to a NUL-terminated UTF-16 string.
unsafe fn from_wide(p: *const u16) -> String {
    let mut len = 0;
    // SAFETY: the caller guarantees a terminating NUL.
    while unsafe { *p.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: `len` code units before the NUL are readable.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len) })
}

/// The user SID of the current process token.
struct UserSid {
    /// A `TOKEN_USER` followed by the SID it points to (8-byte aligned).
    buf: Vec<u64>,
}

impl UserSid {
    fn current() -> io::Result<Self> {
        let mut token: HANDLE = std::ptr::null_mut();
        // SAFETY: GetCurrentProcess returns a pseudo handle that needs no
        // closing; `token` receives a new handle owned below.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = OwnedHandle::new(token).ok_or_else(io::Error::last_os_error)?;
        let mut len = 0u32;
        // SAFETY: a size query with a null buffer; it fails with
        // ERROR_INSUFFICIENT_BUFFER and sets `len`.
        unsafe {
            GetTokenInformation(token.raw(), TokenUser, std::ptr::null_mut(), 0, &mut len);
        }
        if len == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        // SAFETY: `buf` holds at least `len` bytes with 8-byte alignment.
        let ok = unsafe {
            GetTokenInformation(
                token.raw(),
                TokenUser,
                buf.as_mut_ptr().cast(),
                len,
                &mut len,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { buf })
    }

    fn psid(&self) -> PSID {
        // SAFETY: `buf` holds the TOKEN_USER written by GetTokenInformation;
        // its SID pointer points into `buf`, which outlives the result.
        unsafe { (*self.buf.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }

    fn to_sddl(&self) -> io::Result<String> {
        let mut text: PWSTR = std::ptr::null_mut();
        // SAFETY: `psid` is a valid SID; `text` receives a LocalAlloc'd
        // string freed below.
        if unsafe { ConvertSidToStringSidW(self.psid(), &mut text) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: ConvertSidToStringSidW returns a NUL-terminated string.
        let s = unsafe { from_wide(text) };
        // SAFETY: `text` was allocated by ConvertSidToStringSidW.
        unsafe {
            LocalFree(text as HLOCAL);
        }
        Ok(s)
    }
}

/// The current user's SID in string form (`S-1-5-21-...`).
pub fn current_user_sid() -> io::Result<String> {
    UserSid::current()?.to_sddl()
}

/// The local-protocol pipe of the current user:
/// `\\.\pipe\trimasel-ipc-v1-<user-sid>`.
pub fn local_protocol_endpoint() -> io::Result<String> {
    Ok(format!("{LOCAL_PIPE_PREFIX}{}", current_user_sid()?))
}

/// A security descriptor allocated by
/// `ConvertStringSecurityDescriptorToSecurityDescriptorW`.
struct LocalSecurityDescriptor(PSECURITY_DESCRIPTOR);

// SAFETY: the descriptor is not modified after creation; the kernel only
// reads it while creating pipe instances.
unsafe impl Send for LocalSecurityDescriptor {}
// SAFETY: as above; shared reads are safe.
unsafe impl Sync for LocalSecurityDescriptor {}

impl LocalSecurityDescriptor {
    fn from_sddl(sddl: &str) -> io::Result<Self> {
        let text = wide(sddl);
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: `text` is NUL-terminated; `sd` receives a LocalAlloc'd
        // buffer freed in Drop.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(sd))
    }
}

impl Drop for LocalSecurityDescriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSecurityDescriptor...W.
        unsafe {
            LocalFree(self.0 as HLOCAL);
        }
    }
}

/// Published only while the review pipe is reserved by this process.
pub struct ReviewNonce {
    path: std::path::PathBuf,
    pub value: String,
}

impl std::fmt::Debug for ReviewNonce {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReviewNonce(..)")
    }
}

impl ReviewNonce {
    pub fn publish(root: &std::path::Path) -> io::Result<Self> {
        use std::io::Write;
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Security::Cryptography::{
            BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
        };
        use windows_sys::Win32::Storage::FileSystem::{
            CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL,
        };

        let mut bytes = [0u8; 16];
        // SAFETY: the system RNG writes exactly the supplied buffer length.
        if unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                bytes.as_mut_ptr(),
                bytes.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        } != 0
        {
            return Err(io::Error::other("review nonce generation failed"));
        }
        let value = format!("{:032x}", u128::from_be_bytes(bytes));
        let sid = current_user_sid()?;
        let sd = LocalSecurityDescriptor::from_sddl(&format!("O:{sid}D:P(A;;GA;;;{sid})"))?;
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: 0,
        };
        std::fs::create_dir_all(root)?;
        let path = root.join("astarot.nonce");
        let tmp = root.join(format!("astarot.nonce.{}.tmp", std::process::id()));
        let name = wide(&tmp);
        // SAFETY: name and sa live through this call. CREATE_NEW never
        // opens an existing file with inherited permissions.
        let handle = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_WRITE,
                0,
                &sa,
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the new file takes sole ownership of the successful handle.
        let mut file = unsafe { std::fs::File::from_raw_handle(handle) };
        let written = file.write_all(value.as_bytes());
        drop(file);
        if let Err(e) = written.and_then(|_| std::fs::rename(&tmp, &path)) {
            let _ = std::fs::remove_file(tmp);
            return Err(e);
        }
        Ok(Self { path, value })
    }
}

impl Drop for ReviewNonce {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// An unnamed manual-reset event, initially not signaled.
fn new_event() -> io::Result<OwnedHandle> {
    // SAFETY: creating an unnamed event has no preconditions.
    let h = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    OwnedHandle::new(h).ok_or_else(io::Error::last_os_error)
}

fn is_signaled(event: &OwnedHandle) -> bool {
    // SAFETY: `event` is a valid event handle.
    unsafe { WaitForSingleObject(event.raw(), 0) == WAIT_OBJECT_0 }
}

/// Server side of the local-protocol pipe.
pub struct NamedPipeListener {
    endpoint: String,
    name: Vec<u16>,
    security: LocalSecurityDescriptor,
    max_instances: u32,
    /// The instance waiting for the next client.
    pending: Mutex<Option<OwnedHandle>>,
    /// Signaled by [`IpcListener::close`].
    stop: OwnedHandle,
    /// Keep the reservation until the pending pipe handle is dropped.
    _reservation: SingleInstanceLock,
}

impl std::fmt::Debug for NamedPipeListener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NamedPipeListener")
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

enum Connect {
    Connected,
    /// The client left before the server saw it.
    Gone,
    Stopped,
}

impl NamedPipeListener {
    /// Creates the first pipe instance of `endpoint`. Fails with
    /// [`TransportError::AddressInUse`] when the pipe name already exists.
    pub fn bind(endpoint: &str) -> Result<Self, TransportError> {
        Self::bind_with_limit(endpoint, PIPE_UNLIMITED_INSTANCES)
    }

    fn bind_with_limit(endpoint: &str, max_instances: u32) -> Result<Self, TransportError> {
        let sid = current_user_sid().map_err(io_error("current user SID"))?;
        let security = LocalSecurityDescriptor::from_sddl(&format!("O:{sid}D:P(A;;GA;;;{sid})"))
            .map_err(io_error("security descriptor"))?;
        let stop = new_event().map_err(io_error("CreateEventW"))?;
        // Wine can accept a duplicate even with FIRST_PIPE_INSTANCE. Use
        // the same per-session lock as the conversion service, with a
        // distinct name per endpoint. Native pipe names ignore case.
        let key = endpoint
            .to_lowercase()
            .replace('%', "%25")
            .replace('\\', "%5c");
        let reservation = SingleInstanceLock::acquire(&format!(r"Local\TRIMASEL.pipe.{key}"))
            .map_err(io_error("pipe reservation"))?
            .ok_or(TransportError::AddressInUse)?;
        let listener = Self {
            _reservation: reservation,
            endpoint: endpoint.to_owned(),
            name: wide(endpoint),
            security,
            max_instances,
            pending: Mutex::new(None),
            stop,
        };
        let first = listener.create_instance(true)?;
        *listener.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(first);
        Ok(listener)
    }

    fn create_instance(&self, first: bool) -> Result<OwnedHandle, TransportError> {
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.security.0,
            bInheritHandle: 0,
        };
        let mut open_mode = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
        if first {
            open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
        }
        // SAFETY: `name` is NUL-terminated; `sa` and the descriptor it
        // points to outlive the call.
        let h = unsafe {
            CreateNamedPipeW(
                self.name.as_ptr(),
                open_mode,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                self.max_instances,
                BUFFER,
                BUFFER,
                0,
                &sa,
            )
        };
        OwnedHandle::new(h).ok_or_else(|| {
            let code = last_error();
            if first && code == ERROR_ACCESS_DENIED as i32 {
                TransportError::AddressInUse
            } else {
                TransportError::Io {
                    code,
                    context: "CreateNamedPipeW",
                }
            }
        })
    }

    fn wait_for_client(&self, pipe: &OwnedHandle) -> Result<Connect, TransportError> {
        let event = new_event().map_err(io_error("CreateEventW"))?;
        // SAFETY: OVERLAPPED is plain data; all-zero is its initial state.
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = event.raw();
        // SAFETY: `ov` and `event` outlive the operation: it completes, or
        // is cancelled and drained, before this function returns.
        if unsafe { ConnectNamedPipe(pipe.raw(), &mut ov) } != 0 {
            return Ok(Connect::Connected);
        }
        let code = last_error();
        if code == ERROR_PIPE_CONNECTED as i32 {
            return Ok(Connect::Connected);
        }
        if code == ERROR_NO_DATA as i32 {
            return Ok(Connect::Gone);
        }
        if code != ERROR_IO_PENDING as i32 {
            return Err(TransportError::Io {
                code,
                context: "ConnectNamedPipe",
            });
        }
        let handles = [event.raw(), self.stop.raw()];
        // SAFETY: both handles are valid events.
        let wait = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
        if wait == WAIT_OBJECT_0 + 1 {
            // SAFETY: `ov` belongs to the ConnectNamedPipe on `pipe`.
            unsafe { cancel_and_drain(pipe, &ov) };
            return Ok(Connect::Stopped);
        }
        if wait != WAIT_OBJECT_0 {
            let e = os("WaitForMultipleObjects");
            // SAFETY: as above.
            unsafe { cancel_and_drain(pipe, &ov) };
            return Err(e);
        }
        let mut n = 0u32;
        // SAFETY: the operation has completed.
        if unsafe { GetOverlappedResult(pipe.raw(), &ov, &mut n, 0) } != 0 {
            return Ok(Connect::Connected);
        }
        let code = last_error();
        if code == ERROR_NO_DATA as i32 || code == ERROR_BROKEN_PIPE as i32 {
            Ok(Connect::Gone)
        } else {
            Err(TransportError::Io {
                code,
                context: "ConnectNamedPipe",
            })
        }
    }
}

impl IpcListener for NamedPipeListener {
    type Stream = NamedPipeStream;

    fn endpoint(&self) -> &str {
        &self.endpoint
    }

    fn accept(&self) -> Result<NamedPipeStream, TransportError> {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if is_signaled(&self.stop) {
                return Err(TransportError::Closed);
            }
            let pipe = match pending.take() {
                Some(p) => p,
                // A failed replacement may have released the name. Require
                // a fresh first instance before accepting any more clients.
                None => self.create_instance(true)?,
            };
            match self.wait_for_client(&pipe)? {
                Connect::Connected => {
                    // Keep the name reserved for the next client.
                    *pending = self.create_instance(false).ok();
                    return NamedPipeStream::from_handle(pipe).map_err(io_error("CreateEventW"));
                }
                Connect::Gone => {
                    // Create the replacement before this instance closes,
                    // so the name never becomes free.
                    *pending = Some(self.create_instance(false)?);
                }
                Connect::Stopped => return Err(TransportError::Closed),
            }
        }
    }

    fn close(&self) {
        // SAFETY: `stop` is a valid event handle.
        unsafe {
            SetEvent(self.stop.raw());
        }
    }
}

#[derive(Debug)]
struct StreamInner {
    deadline: Option<Instant>,
    pipe: OwnedHandle,
    /// Signaled by [`IpcStream::shutdown`].
    shutdown: OwnedHandle,
}

impl StreamInner {
    /// Runs one overlapped read or write issued by `start`. Returns the
    /// bytes transferred, or `None` when the stream was shut down.
    fn run(&self, start: impl FnOnce(*mut OVERLAPPED) -> BOOL) -> io::Result<Option<u32>> {
        // An operation that could complete at once would otherwise still
        // succeed after shutdown.
        if is_signaled(&self.shutdown) {
            return Ok(None);
        }
        if self.deadline.is_some_and(|end| Instant::now() >= end) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let event = new_event()?;
        // SAFETY: OVERLAPPED is plain data; all-zero is its initial state.
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = event.raw();
        if start(&mut ov) == 0 {
            let code = last_error();
            if code != ERROR_IO_PENDING as i32 {
                return Err(io::Error::from_raw_os_error(code));
            }
            let handles = [event.raw(), self.shutdown.raw()];
            // A Windows wait can expire before the shared exchange deadline.
            // Keep waiting on the same operation so a timeout also rules out
            // an immediate write on the next call.
            let wait = loop {
                let wait_ms = match self.deadline {
                    None => INFINITE,
                    Some(end) => {
                        let left = end.saturating_duration_since(Instant::now());
                        if left.is_zero() {
                            break WAIT_TIMEOUT;
                        }
                        left.as_nanos()
                            .div_ceil(1_000_000)
                            .min(u128::from(INFINITE - 1)) as u32
                    }
                };
                // SAFETY: both handles remain valid until the operation is drained.
                let status = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, wait_ms) };
                if status != WAIT_TIMEOUT {
                    break status;
                }
            };
            if wait == WAIT_OBJECT_0 + 1 {
                // SAFETY: `ov` belongs to the operation just issued on `pipe`.
                unsafe { cancel_and_drain(&self.pipe, &ov) };
                return Ok(None);
            }
            if wait != WAIT_OBJECT_0 {
                let e = if wait == WAIT_TIMEOUT {
                    io::ErrorKind::TimedOut.into()
                } else {
                    io::Error::last_os_error()
                };
                // SAFETY: as above.
                unsafe { cancel_and_drain(&self.pipe, &ov) };
                return Err(e);
            }
        }
        let mut n = 0u32;
        // SAFETY: the operation has completed (synchronously or signaled).
        if unsafe { GetOverlappedResult(self.pipe.raw(), &ov, &mut n, 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Some(n))
    }
}

fn is_disconnect(e: &io::Error) -> bool {
    matches!(
        e.raw_os_error(),
        Some(c) if c == ERROR_BROKEN_PIPE as i32
            || c == ERROR_PIPE_NOT_CONNECTED as i32
            || c == ERROR_NO_DATA as i32
    )
}

/// One connected end of the local-protocol pipe (server or client side).
#[derive(Debug)]
pub struct NamedPipeStream {
    inner: Arc<StreamInner>,
}

impl NamedPipeStream {
    fn from_handle(pipe: OwnedHandle) -> io::Result<Self> {
        Ok(Self {
            inner: Arc::new(StreamInner {
                deadline: None,
                pipe,
                shutdown: new_event()?,
            }),
        })
    }

    /// Connects to a listening [`NamedPipeListener`], waiting up to
    /// `timeout` while every instance is busy. Refuses a pipe that is not
    /// owned by the current user ([`TransportError::UntrustedServer`]).
    pub fn connect(endpoint: &str, timeout: Duration) -> Result<Self, TransportError> {
        let deadline = super::pipe::Deadline::new(timeout);
        let name = wide(endpoint);
        let pipe = super::pipe::open(
            &name,
            deadline,
            FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
        )?;
        let user = UserSid::current().map_err(io_error("current user SID"))?;
        if !owned_by(&pipe, &user)? {
            return Err(TransportError::UntrustedServer);
        }
        Self::from_handle(pipe).map_err(io_error("CreateEventW"))
    }

    /// Connects as the current user and bounds all subsequent reads and
    /// writes by one shared exchange deadline, including partial frames.
    pub fn connect_for_exchange(endpoint: &str, timeout: Duration) -> Result<Self, TransportError> {
        let mut stream = Self::connect(endpoint, timeout)?;
        Arc::get_mut(&mut stream.inner)
            .expect("fresh connection")
            .deadline = Some(Instant::now() + timeout);
        Ok(stream)
    }

    /// Security descriptor of the pipe in SDDL form (owner and DACL), for
    /// verification.
    pub fn security_sddl(&self) -> io::Result<String> {
        use windows_sys::Win32::Security::Authorization::ConvertSecurityDescriptorToStringSecurityDescriptorW;
        use windows_sys::Win32::Security::DACL_SECURITY_INFORMATION;
        let info = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: `pipe` is valid; `sd` receives a LocalAlloc'd buffer freed
        // below.
        let status = unsafe {
            GetSecurityInfo(
                self.inner.pipe.raw(),
                SE_FILE_OBJECT,
                info,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut sd,
            )
        };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let mut text: PWSTR = std::ptr::null_mut();
        // SAFETY: `sd` is valid; `text` receives a LocalAlloc'd string.
        let ok = unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                sd,
                SDDL_REVISION_1,
                info,
                &mut text,
                std::ptr::null_mut(),
            )
        };
        let result = if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            // SAFETY: a NUL-terminated string from the call above.
            let s = unsafe { from_wide(text) };
            // SAFETY: allocated by ConvertSecurityDescriptorToString...W.
            unsafe {
                LocalFree(text as HLOCAL);
            }
            Ok(s)
        };
        // SAFETY: allocated by GetSecurityInfo.
        unsafe {
            LocalFree(sd as HLOCAL);
        }
        result
    }
}

/// `true` when the owner of `pipe` is `user`.
fn owned_by(pipe: &OwnedHandle, user: &UserSid) -> Result<bool, TransportError> {
    let mut owner: PSID = std::ptr::null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `pipe` is valid; `owner` points into `sd`, which is freed
    // after the comparison.
    let status = unsafe {
        GetSecurityInfo(
            pipe.raw(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut sd,
        )
    };
    if status != 0 {
        return Err(TransportError::Io {
            code: status as i32,
            context: "GetSecurityInfo",
        });
    }
    // SAFETY: both SIDs are valid for the duration of the call.
    let same = !owner.is_null() && unsafe { EqualSid(owner, user.psid()) } != 0;
    // SAFETY: allocated by GetSecurityInfo.
    unsafe {
        LocalFree(sd as HLOCAL);
    }
    Ok(same)
}

impl io::Read for NamedPipeStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let len = buf.len().min(u32::MAX as usize) as u32;
        let ptr = buf.as_mut_ptr();
        let pipe = self.inner.pipe.raw();
        loop {
            // SAFETY: `buf` stays borrowed until `run` returns, and `run`
            // completes or cancels and drains the operation before returning.
            let result = self
                .inner
                .run(|ov| unsafe { ReadFile(pipe, ptr, len, std::ptr::null_mut(), ov) });
            return match result {
                // A successful zero-byte read means the peer wrote zero
                // bytes; the end of the stream comes as ERROR_BROKEN_PIPE.
                Ok(Some(0)) => continue,
                Ok(Some(n)) => Ok(n as usize),
                Ok(None) => Ok(0),
                Err(e) if is_disconnect(&e) => Ok(0),
                Err(e) => Err(e),
            };
        }
    }
}

impl io::Write for NamedPipeStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let len = buf.len().min(u32::MAX as usize) as u32;
        let ptr = buf.as_ptr();
        let pipe = self.inner.pipe.raw();
        // SAFETY: as in `read`.
        let result = self
            .inner
            .run(|ov| unsafe { WriteFile(pipe, ptr, len, std::ptr::null_mut(), ov) })?;
        match result {
            Some(n) => Ok(n as usize),
            None => Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "local protocol stream was shut down",
            )),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl IpcStream for NamedPipeStream {
    fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            inner: Arc::clone(&self.inner),
        })
    }

    fn shutdown(&self) {
        // SAFETY: `shutdown` is a valid event handle.
        unsafe {
            SetEvent(self.inner.shutdown.raw());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn unique(name: &str) -> String {
        format!(r"\\.\pipe\trimasel-test-{}-{name}", std::process::id())
    }

    #[test]
    fn endpoint_names_the_current_user() {
        let e = local_protocol_endpoint().unwrap();
        let sid = e.strip_prefix(LOCAL_PIPE_PREFIX).unwrap();
        // Local and domain accounts start with S-1-5-, Entra ID accounts
        // with S-1-12-1-.
        assert!(sid.starts_with("S-1-"), "{e}");
    }

    #[test]
    fn stalled_exchange_expires_and_cancels_pending_io() {
        let listener = NamedPipeListener::bind(&unique("deadline")).unwrap();
        let mut client =
            NamedPipeStream::connect_for_exchange(listener.endpoint(), Duration::from_millis(100))
                .unwrap();
        let _server = listener.accept().unwrap();
        assert_eq!(
            client.read(&mut [0]).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        assert_eq!(
            client.write(b"late").unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
    }

    #[test]
    fn bytes_flow_both_ways() {
        let listener = NamedPipeListener::bind(&unique("rt")).unwrap();
        let mut client =
            NamedPipeStream::connect(listener.endpoint(), Duration::from_secs(2)).unwrap();
        let mut server = listener.accept().unwrap();
        client.write_all(b"hello\n").unwrap();
        let mut buf = [0u8; 6];
        server.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"hello\n");
        server.write_all("こんにちは\n".as_bytes()).unwrap();
        let mut buf = vec![0u8; "こんにちは\n".len()];
        client.read_exact(&mut buf).unwrap();
        assert_eq!(buf, "こんにちは\n".as_bytes());
        // A server-side close reaches the client as end of stream.
        drop(server);
        assert_eq!(client.read(&mut [0u8; 4]).unwrap(), 0);
    }

    /// The DACL of the pipe as (ACE type, access mask, SID is the current
    /// user) for each entry, read with the ACL API so SDDL aliases do not
    /// matter.
    fn dacl_entries(stream: &NamedPipeStream) -> Vec<(u8, u32, bool)> {
        use windows_sys::Win32::Security::{
            ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
            DACL_SECURITY_INFORMATION, GetAce, GetAclInformation,
        };
        let user = UserSid::current().unwrap();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: valid pipe handle; `dacl` points into `sd`, freed below.
        let status = unsafe {
            GetSecurityInfo(
                stream.inner.pipe.raw(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut dacl,
                std::ptr::null_mut(),
                &mut sd,
            )
        };
        assert_eq!(status, 0);
        assert!(!dacl.is_null(), "a null DACL would allow everyone");
        // SAFETY: ACL_SIZE_INFORMATION is plain data.
        let mut info: ACL_SIZE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: `dacl` is valid; `info` has the requested size.
        let ok = unsafe {
            GetAclInformation(
                dacl,
                (&mut info as *mut ACL_SIZE_INFORMATION).cast(),
                std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            )
        };
        assert_ne!(ok, 0);
        let mut entries = Vec::new();
        for i in 0..info.AceCount {
            let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
            // SAFETY: `i` is below the ACE count of a valid ACL.
            assert_ne!(unsafe { GetAce(dacl, i, &mut ace) }, 0);
            // SAFETY: every ACE starts with an ACE_HEADER.
            let header = unsafe { *ace.cast::<ACE_HEADER>() };
            // SAFETY: allowed and denied ACEs share the ACCESS_ALLOWED_ACE
            // layout (header, mask, SID).
            let (mask, sid) = unsafe {
                let a = ace.cast::<ACCESS_ALLOWED_ACE>();
                ((*a).Mask, std::ptr::addr_of_mut!((*a).SidStart).cast())
            };
            // SAFETY: both SIDs are valid.
            let is_user = unsafe { EqualSid(sid, user.psid()) } != 0;
            entries.push((header.AceType, mask, is_user));
        }
        // SAFETY: allocated by GetSecurityInfo.
        unsafe {
            LocalFree(sd as HLOCAL);
        }
        entries
    }

    #[test]
    fn dacl_allows_only_the_current_user() {
        /// `ACCESS_ALLOWED_ACE_TYPE` from `winnt.h`.
        const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
        let listener = NamedPipeListener::bind(&unique("dacl")).unwrap();
        let client = NamedPipeStream::connect(listener.endpoint(), Duration::from_secs(2)).unwrap();
        let sddl = client.security_sddl().unwrap();
        let entries = dacl_entries(&client);
        assert_eq!(entries.len(), 1, "{sddl}");
        let (ace_type, mask, is_user) = entries[0];
        assert_eq!(ace_type, ACCESS_ALLOWED_ACE_TYPE, "{sddl}");
        assert!(is_user, "{sddl}");
        assert_ne!(mask, 0, "{sddl}");
        let user = UserSid::current().unwrap();
        assert!(owned_by(&client.inner.pipe, &user).unwrap(), "{sddl}");
    }

    #[test]
    fn shutdown_stops_io_that_could_complete_at_once() {
        let listener = NamedPipeListener::bind(&unique("shutnow")).unwrap();
        let mut client =
            NamedPipeStream::connect(listener.endpoint(), Duration::from_secs(2)).unwrap();
        let mut server = listener.accept().unwrap();
        client.write_all(b"queued\n").unwrap();
        std::thread::sleep(Duration::from_millis(50));
        server.shutdown();
        assert_eq!(server.read(&mut [0u8; 16]).unwrap(), 0);
        assert!(server.write_all(b"x").is_err());
    }

    #[test]
    fn zero_byte_write_does_not_end_the_stream() {
        let listener = NamedPipeListener::bind(&unique("zero")).unwrap();
        let mut client =
            NamedPipeStream::connect(listener.endpoint(), Duration::from_secs(2)).unwrap();
        let mut server = listener.accept().unwrap();
        let pipe = client.inner.pipe.raw();
        // Write::write returns early for empty slices. Issue a real zero-byte
        // write and require completion before checking the next message.
        // SAFETY: no buffer is read and run keeps the OVERLAPPED alive.
        let written = client
            .inner
            .run(|ov| unsafe { WriteFile(pipe, std::ptr::null(), 0, std::ptr::null_mut(), ov) })
            .unwrap();
        assert_eq!(written, Some(0));
        client.write_all(b"ok\n").unwrap();
        let mut buf = [0u8; 3];
        server.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"ok\n");
    }

    #[test]
    fn data_written_before_a_server_close_is_still_read() {
        let listener = NamedPipeListener::bind(&unique("linger")).unwrap();
        let mut client =
            NamedPipeStream::connect(listener.endpoint(), Duration::from_secs(2)).unwrap();
        let mut server = listener.accept().unwrap();
        server.write_all(b"last words\n").unwrap();
        drop(server);
        let mut text = Vec::new();
        client.read_to_end(&mut text).unwrap();
        assert_eq!(text, b"last words\n");
    }

    #[test]
    fn second_listener_on_the_same_name_is_refused() {
        let name = unique("dup");
        let _first = NamedPipeListener::bind(&name).unwrap();
        assert_eq!(
            NamedPipeListener::bind(&name).unwrap_err(),
            TransportError::AddressInUse
        );
    }

    #[test]
    fn reservation_ignores_case_and_ends_with_listener() {
        let name = unique("reservation");
        let first = NamedPipeListener::bind(&name).unwrap();
        assert_eq!(
            NamedPipeListener::bind(&name.to_uppercase()).unwrap_err(),
            TransportError::AddressInUse
        );
        drop(first);
        NamedPipeListener::bind(&name).unwrap();
    }

    #[test]
    fn accept_recovers_when_windows_refuses_a_spare_pipe() {
        let name = unique("no-spare");
        // Limit just this endpoint. The connected instance occupies its only slot.
        let listener = Arc::new(NamedPipeListener::bind_with_limit(&name, 1).unwrap());
        let timeout = Duration::from_secs(5);
        let mut client = NamedPipeStream::connect(&name, timeout).unwrap();
        let mut server = listener.accept().unwrap();
        assert!(listener.pending.lock().unwrap().is_none());
        assert_eq!(
            listener.create_instance(false).unwrap_err(),
            TransportError::Io {
                code: windows_sys::Win32::Foundation::ERROR_PIPE_BUSY as i32,
                context: "CreateNamedPipeW",
            }
        );
        server.write_all(b"a").unwrap();
        let mut byte = [0];
        client.read_exact(&mut byte).unwrap();
        assert_eq!(byte, *b"a");
        drop(client);
        drop(server);

        assert_eq!(
            NamedPipeListener::bind(&name).unwrap_err(),
            TransportError::AddressInUse
        );
        let accepting = Arc::clone(&listener);
        let worker = std::thread::spawn(move || accepting.accept());
        // The name can be absent until accept creates a new first instance.
        let deadline = std::time::Instant::now() + timeout;
        let mut client = loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            match NamedPipeStream::connect(&name, remaining) {
                Ok(client) => break client,
                Err(TransportError::NotFound) if !remaining.is_zero() => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(err) => {
                    listener.close();
                    let _ = worker.join().unwrap();
                    panic!("reconnect failed: {err:?}");
                }
            }
        };
        let mut server = worker.join().unwrap().unwrap();
        client.write_all(b"b").unwrap();
        server.read_exact(&mut byte).unwrap();
        assert_eq!(byte, *b"b");
    }

    #[test]
    fn name_stays_reserved_between_clients() {
        let listener = NamedPipeListener::bind(&unique("seq")).unwrap();
        for _ in 0..3 {
            let client =
                NamedPipeStream::connect(listener.endpoint(), Duration::from_secs(2)).unwrap();
            let server = listener.accept().unwrap();
            drop(client);
            drop(server);
        }
        assert_eq!(
            NamedPipeListener::bind(listener.endpoint()).unwrap_err(),
            TransportError::AddressInUse
        );
    }

    #[test]
    fn close_wakes_accept_and_shutdown_wakes_read() {
        let listener = Arc::new(NamedPipeListener::bind(&unique("close")).unwrap());
        let l2 = Arc::clone(&listener);
        let acceptor = std::thread::spawn(move || l2.accept().map(|_| ()));
        std::thread::sleep(Duration::from_millis(100));
        listener.close();
        assert_eq!(acceptor.join().unwrap(), Err(TransportError::Closed));

        let listener = NamedPipeListener::bind(&unique("shut")).unwrap();
        let _client =
            NamedPipeStream::connect(listener.endpoint(), Duration::from_secs(2)).unwrap();
        let server = listener.accept().unwrap();
        let mut reader = server.try_clone().unwrap();
        let blocked = std::thread::spawn(move || reader.read(&mut [0u8; 8]).unwrap());
        std::thread::sleep(Duration::from_millis(100));
        server.shutdown();
        assert_eq!(blocked.join().unwrap(), 0);
    }

    #[test]
    fn missing_pipe_is_not_found() {
        for timeout in [Duration::ZERO, Duration::from_millis(200), Duration::MAX] {
            assert_eq!(
                NamedPipeStream::connect(&unique("missing"), timeout).unwrap_err(),
                TransportError::NotFound
            );
        }
    }
}
