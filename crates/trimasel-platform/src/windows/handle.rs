//! Owned Win32 handle.

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};

/// Closes the handle on drop.
#[derive(Debug)]
pub(crate) struct OwnedHandle(HANDLE);

// SAFETY: a Win32 kernel handle may be used and closed from any thread.
unsafe impl Send for OwnedHandle {}
// SAFETY: the wrapped handle is only passed to thread-safe kernel APIs.
unsafe impl Sync for OwnedHandle {}

impl OwnedHandle {
    /// Wraps `h`; returns `None` for null or `INVALID_HANDLE_VALUE`.
    pub(crate) fn new(h: HANDLE) -> Option<Self> {
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Self(h))
        }
    }

    pub(crate) fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: `self.0` is a valid handle owned exclusively by this value.
        unsafe {
            CloseHandle(self.0);
        }
    }
}
