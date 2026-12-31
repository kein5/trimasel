//! Mozc session IPC over a Windows Named Pipe.
//!
//! Mozc's Windows server serves one message-mode pipe instance per request:
//! the client opens the pipe, writes one request message, reads one response
//! message, and closes. Overlapped I/O bounds every step by the timeout.

use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_MORE_DATA, ERROR_PIPE_BUSY, GENERIC_READ,
    GENERIC_WRITE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES, OPEN_EXISTING, ReadFile,
    WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{
    GetNamedPipeServerProcessId, PIPE_READMODE_MESSAGE, SetNamedPipeHandleState, WaitNamedPipeW,
};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

use super::handle::OwnedHandle;
use super::{last_error, wide};
use crate::ipc::{IpcTransport, TransportError};

/// Largest response TRIMASEL accepts (Mozc responses are a few KiB).
const MAX_RESPONSE: usize = 8 * 1024 * 1024;
const READ_CHUNK: usize = 64 * 1024;

/// Named Pipe client transport.
#[derive(Clone, Copy, Debug, Default)]
pub struct NamedPipeTransport;

fn os(context: &'static str) -> TransportError {
    TransportError::Io {
        code: last_error(),
        context,
    }
}

#[derive(Clone, Copy)]
pub(super) struct Deadline {
    start: Instant,
    timeout: Duration,
}

impl Deadline {
    pub(super) fn new(timeout: Duration) -> Self {
        Self {
            start: Instant::now(),
            timeout,
        }
    }

    fn remaining_ms(self) -> Option<u32> {
        let left = self.timeout.saturating_sub(self.start.elapsed());
        if left.is_zero() {
            return None;
        }
        Some(left.as_millis().clamp(1, u128::from(u32::MAX - 1)) as u32)
    }
}

/// Opens the client end of a pipe, waiting while every instance is busy.
/// `flags` are the `CreateFileW` flags (overlapped I/O, security QoS).
pub(super) fn open(
    name: &[u16],
    deadline: Deadline,
    flags: FILE_FLAGS_AND_ATTRIBUTES,
) -> Result<OwnedHandle, TransportError> {
    loop {
        // SAFETY: `name` is a NUL-terminated UTF-16 string; other pointer
        // arguments are null as allowed by CreateFileW.
        let h = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                flags,
                std::ptr::null_mut(),
            )
        };
        if let Some(h) = OwnedHandle::new(h) {
            return Ok(h);
        }
        let code = last_error();
        if code == ERROR_FILE_NOT_FOUND as i32 {
            return Err(TransportError::NotFound);
        }
        if code != ERROR_PIPE_BUSY as i32 {
            return Err(TransportError::Io {
                code,
                context: "CreateFileW",
            });
        }
        let Some(ms) = deadline.remaining_ms() else {
            return Err(TransportError::Timeout);
        };
        // SAFETY: `name` is a NUL-terminated UTF-16 string.
        let ok = unsafe { WaitNamedPipeW(name.as_ptr(), ms) };
        if ok == 0 && deadline.remaining_ms().is_none() {
            return Err(TransportError::Timeout);
        }
    }
}

/// Cancels the pending operation on `ov` and waits until the kernel no
/// longer uses `ov` or its buffer.
///
/// # Safety
///
/// `ov` must belong to an operation issued on `pipe`.
pub(super) unsafe fn cancel_and_drain(pipe: &OwnedHandle, ov: &OVERLAPPED) {
    let mut n = 0u32;
    // SAFETY: per the function contract.
    unsafe {
        CancelIoEx(pipe.raw(), ov);
        GetOverlappedResult(pipe.raw(), ov, &mut n, 1);
    }
}

fn finish_wait(wait: u32, drain: impl FnOnce()) -> Result<(), TransportError> {
    let error = match wait {
        WAIT_OBJECT_0 => return Ok(()),
        WAIT_TIMEOUT => TransportError::Timeout,
        // Save the wait error before cancellation changes the last OS error.
        _ => os("WaitForSingleObject"),
    };
    drain();
    Err(error)
}

/// Runs one overlapped operation to completion or timeout. `start` issues
/// the call and returns its BOOL result. Returns the bytes transferred and
/// whether the message continues (`ERROR_MORE_DATA`).
fn overlapped<F>(
    pipe: &OwnedHandle,
    deadline: Deadline,
    context: &'static str,
    start: F,
) -> Result<(u32, bool), TransportError>
where
    F: FnOnce(*mut OVERLAPPED) -> i32,
{
    // SAFETY: creating an unnamed manual-reset event has no preconditions.
    let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    let event = OwnedHandle::new(event).ok_or_else(|| os("CreateEventW"))?;
    // SAFETY: OVERLAPPED is plain data; all-zero is its documented initial state.
    let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
    ov.hEvent = event.raw();
    let ok = start(&mut ov);
    if ok == 0 {
        let code = last_error();
        if code == ERROR_MORE_DATA as i32 {
            // Completed synchronously with more data to read.
        } else if code != ERROR_IO_PENDING as i32 {
            return Err(TransportError::Io { code, context });
        } else {
            let ms = deadline.remaining_ms().unwrap_or(0);
            // SAFETY: `event` is a valid event handle.
            let wait = unsafe { WaitForSingleObject(event.raw(), ms) };
            finish_wait(wait, || {
                // SAFETY: the operation on this pipe still owns ov and its buffer.
                unsafe { cancel_and_drain(pipe, &ov) };
            })?;
        }
    }
    let mut n = 0u32;
    // SAFETY: the operation on `ov` has completed (or completed
    // synchronously); GetOverlappedResult only reads its status.
    let done = unsafe { GetOverlappedResult(pipe.raw(), &ov, &mut n, 1) };
    if done != 0 {
        return Ok((n, false));
    }
    let code = last_error();
    if code == ERROR_MORE_DATA as i32 {
        Ok((n, true))
    } else {
        Err(TransportError::Io { code, context })
    }
}

impl IpcTransport for NamedPipeTransport {
    fn round_trip(
        &self,
        endpoint: &str,
        request: &[u8],
        expected_server_pid: Option<u32>,
        timeout: Duration,
    ) -> Result<Vec<u8>, TransportError> {
        let deadline = Deadline::new(timeout);
        let name = wide(endpoint);
        let pipe = open(&name, deadline, FILE_FLAG_OVERLAPPED)?;

        if let Some(expected) = expected_server_pid {
            let mut actual = 0u32;
            // SAFETY: `pipe` is a valid pipe handle; `actual` is writable.
            if unsafe { GetNamedPipeServerProcessId(pipe.raw(), &mut actual) } == 0 {
                return Err(os("GetNamedPipeServerProcessId"));
            }
            if actual != expected {
                return Err(TransportError::WrongServer { expected, actual });
            }
        }

        let mode = PIPE_READMODE_MESSAGE;
        // SAFETY: `pipe` is a valid pipe handle; `mode` outlives the call.
        if unsafe { SetNamedPipeHandleState(pipe.raw(), &mode, std::ptr::null(), std::ptr::null()) }
            == 0
        {
            return Err(os("SetNamedPipeHandleState"));
        }

        let len = u32::try_from(request.len()).map_err(|_| TransportError::Io {
            code: -1,
            context: "request too large",
        })?;
        // SAFETY: `request` stays alive and unmoved until `overlapped`
        // returns, which waits for (or cancels and drains) the operation.
        let (written, _) = overlapped(&pipe, deadline, "WriteFile", |ov| unsafe {
            WriteFile(pipe.raw(), request.as_ptr(), len, std::ptr::null_mut(), ov)
        })?;
        if written != len {
            return Err(TransportError::Io {
                code: -1,
                context: "short write",
            });
        }

        let mut response = Vec::new();
        let mut chunk = vec![0u8; READ_CHUNK];
        loop {
            let buf = chunk.as_mut_ptr();
            // SAFETY: `chunk` stays alive and unmoved until `overlapped`
            // returns, which waits for (or cancels and drains) the operation.
            let (n, more) = overlapped(&pipe, deadline, "ReadFile", |ov| unsafe {
                ReadFile(pipe.raw(), buf, READ_CHUNK as u32, std::ptr::null_mut(), ov)
            })?;
            response.extend_from_slice(&chunk[..n as usize]);
            if response.len() > MAX_RESPONSE {
                return Err(TransportError::Io {
                    code: -1,
                    context: "response too large",
                });
            }
            if !more {
                return Ok(response);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfinished_waits_drain_io_and_preserve_the_wait_error() {
        use windows_sys::Win32::Foundation::{SetLastError, WAIT_FAILED};

        assert_eq!(
            finish_wait(WAIT_OBJECT_0, || panic!("already complete")),
            Ok(())
        );
        for (wait, expected) in [
            (WAIT_TIMEOUT, TransportError::Timeout),
            (
                WAIT_FAILED,
                TransportError::Io {
                    code: 6,
                    context: "WaitForSingleObject",
                },
            ),
        ] {
            let mut drained = false;
            // SAFETY: sets only this test thread's last error.
            unsafe { SetLastError(6) };
            let result = finish_wait(wait, || {
                drained = true;
                // SAFETY: simulate cancellation replacing this thread's error.
                unsafe { SetLastError(0) };
            });
            assert!(drained);
            assert_eq!(result, Err(expected));
        }
    }

    #[test]
    fn windows_wait_stays_finite_even_for_the_longest_timeout() {
        assert_eq!(Deadline::new(Duration::ZERO).remaining_ms(), None);
        assert_eq!(
            Deadline::new(Duration::MAX).remaining_ms(),
            Some(u32::MAX - 1)
        );
    }

    #[test]
    fn only_the_expected_server_receives_the_request() {
        use windows_sys::Win32::Foundation::{
            ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_NOT_CONNECTED,
        };
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX,
        };
        use windows_sys::Win32::System::Pipes::{
            CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE,
        };

        let actual = std::process::id();
        for expected in [actual.wrapping_add(1), actual] {
            let endpoint = format!(r"\\.\pipe\trimasel-test-{actual}-{expected}");
            let name = wide(&endpoint);
            // SAFETY: the name is NUL-terminated. The server owns the new
            // synchronous handle and uses the default security descriptor.
            let server = OwnedHandle::new(unsafe {
                CreateNamedPipeW(
                    name.as_ptr(),
                    PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                    PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_REJECT_REMOTE_CLIENTS,
                    1,
                    256,
                    256,
                    0,
                    std::ptr::null(),
                )
            })
            .unwrap();
            // The instance accepts a client immediately. With no reply the
            // matching client times out, leaving its queued message to read.
            let result = NamedPipeTransport.round_trip(
                &endpoint,
                b"probe",
                Some(expected),
                Duration::from_millis(200),
            );
            if expected == actual {
                assert_eq!(result, Err(TransportError::Timeout));
            } else {
                assert_eq!(
                    result,
                    Err(TransportError::WrongServer { expected, actual })
                );
            }
            let mut bytes = [0u8; 16];
            let mut count = 0;
            // SAFETY: this synchronous read has a writable buffer and count.
            // The client has closed, so it cannot block waiting for more data.
            let ok = unsafe {
                ReadFile(
                    server.raw(),
                    bytes.as_mut_ptr(),
                    bytes.len() as u32,
                    &mut count,
                    std::ptr::null_mut(),
                )
            };
            if expected == actual {
                assert_ne!(ok, 0);
                assert_eq!(&bytes[..count as usize], b"probe");
            } else {
                assert_eq!(ok, 0);
                assert!(matches!(
                    last_error() as u32,
                    ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED | ERROR_NO_DATA
                ));
                assert_eq!(count, 0);
            }
        }
    }

    #[test]
    fn missing_pipe_is_not_found() {
        for timeout in [Duration::ZERO, Duration::from_millis(200), Duration::MAX] {
            let r = NamedPipeTransport.round_trip(
                r"\\.\pipe\trimasel.test.does-not-exist",
                b"x",
                None,
                timeout,
            );
            assert_eq!(r, Err(TransportError::NotFound));
        }
    }
}
