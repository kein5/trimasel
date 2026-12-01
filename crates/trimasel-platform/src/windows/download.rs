//! HTTPS download through WinHTTP.
//!
//! WinHTTP uses the system's TLS stack, certificate store, and proxy
//! settings, so TRIMASEL bundles no TLS library. Requests carry no cookies
//! or credentials; redirects are followed only from `https://` to
//! `https://` (WinHTTP's default policy, set explicitly here).

use std::ffi::c_void;
use std::ops::ControlFlow;

use windows_sys::Win32::Networking::WinHttp::{
    ERROR_WINHTTP_TIMEOUT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
    WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_FLAG_NUMBER64, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
};

use super::{last_error, wide};
use crate::download::{DownloadError, DownloadRequest, DownloadSink, Downloader, parse_https_url};

const READ_CHUNK: usize = 64 * 1024;

/// WinHTTP handle closed on drop.
#[derive(Debug)]
struct Internet(*mut c_void);

impl Internet {
    fn new(h: *mut c_void, context: &'static str) -> Result<Self, DownloadError> {
        if h.is_null() {
            Err(os(context))
        } else {
            Ok(Self(h))
        }
    }
}

impl Drop for Internet {
    fn drop(&mut self) {
        // SAFETY: `self.0` is a valid WinHTTP handle owned by this value.
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn os(context: &'static str) -> DownloadError {
    let code = last_error();
    if code == ERROR_WINHTTP_TIMEOUT as i32 {
        DownloadError::Timeout
    } else {
        DownloadError::Io { code, context }
    }
}

fn set_u32_option(h: &Internet, option: u32, value: u32) -> bool {
    // SAFETY: `value` outlives the call and its size is passed.
    unsafe {
        WinHttpSetOption(
            h.0,
            option,
            (&value as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        ) != 0
    }
}

/// [`Downloader`] over WinHTTP.
#[derive(Clone, Debug)]
pub struct WinHttpDownloader {
    user_agent: String,
}

impl Default for WinHttpDownloader {
    fn default() -> Self {
        Self {
            user_agent: format!("TRIMASEL/{}", env!("CARGO_PKG_VERSION")),
        }
    }
}

impl WinHttpDownloader {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Downloader for WinHttpDownloader {
    fn download(
        &self,
        request: &DownloadRequest<'_>,
        sink: &mut dyn DownloadSink,
    ) -> Result<(), DownloadError> {
        let url = parse_https_url(request.url).ok_or(DownloadError::InsecureUrl)?;
        let timeout_ms = request.timeout.as_millis().clamp(1, i32::MAX as u128) as i32;

        let agent = wide(&self.user_agent);
        // SAFETY: `agent` is NUL-terminated; null proxy arguments are allowed
        // with WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY (Windows 8.1 and later).
        let session = Internet::new(
            unsafe {
                WinHttpOpen(
                    agent.as_ptr(),
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                )
            },
            "WinHttpOpen",
        )?;
        // SAFETY: valid session handle.
        if unsafe { WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms) }
            == 0
        {
            return Err(os("WinHttpSetTimeouts"));
        }
        // TLS 1.3 is not available on every Windows 10 build; fall back to
        // TLS 1.2 alone when the combined value is refused.
        if !set_u32_option(
            &session,
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
        ) && !set_u32_option(
            &session,
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
        ) {
            return Err(os("WinHttpSetOption(SECURE_PROTOCOLS)"));
        }
        if !set_u32_option(
            &session,
            WINHTTP_OPTION_REDIRECT_POLICY,
            WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
        ) {
            return Err(os("WinHttpSetOption(REDIRECT_POLICY)"));
        }

        let host = wide(url.host);
        // SAFETY: valid session handle; `host` is NUL-terminated.
        let connect = Internet::new(
            unsafe { WinHttpConnect(session.0, host.as_ptr(), url.port, 0) },
            "WinHttpConnect",
        )?;
        let verb = wide("GET");
        let path = wide(url.path_and_query);
        // SAFETY: valid connection handle; strings are NUL-terminated; null
        // version, referrer, and accept types select the defaults.
        let req = Internet::new(
            unsafe {
                WinHttpOpenRequest(
                    connect.0,
                    verb.as_ptr(),
                    path.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    WINHTTP_FLAG_SECURE,
                )
            },
            "WinHttpOpenRequest",
        )?;
        // SAFETY: valid request handle; no extra headers or body.
        if unsafe { WinHttpSendRequest(req.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) } == 0
        {
            return Err(os("WinHttpSendRequest"));
        }
        // SAFETY: valid request handle; the reserved argument must be null.
        if unsafe { WinHttpReceiveResponse(req.0, std::ptr::null_mut()) } == 0 {
            return Err(os("WinHttpReceiveResponse"));
        }

        let mut status: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: `status` is a writable u32 and `size` its size in bytes.
        if unsafe {
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                (&mut status as *mut u32).cast(),
                &mut size,
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Err(os("WinHttpQueryHeaders(STATUS_CODE)"));
        }
        if status != 200 {
            return Err(DownloadError::HttpStatus(
                u16::try_from(status).unwrap_or(u16::MAX),
            ));
        }

        let mut length: u64 = 0;
        let mut size = std::mem::size_of::<u64>() as u32;
        // SAFETY: `length` is a writable u64 and `size` its size in bytes.
        let has_length = unsafe {
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER64,
                std::ptr::null(),
                (&mut length as *mut u64).cast(),
                &mut size,
                std::ptr::null_mut(),
            )
        } != 0;
        if sink.on_response(has_length.then_some(length)).is_break() {
            return Err(DownloadError::Stopped);
        }

        let mut buf = vec![0u8; READ_CHUNK];
        loop {
            let mut read: u32 = 0;
            // SAFETY: `buf` is writable for `buf.len()` bytes; `read` is
            // writable.
            if unsafe {
                WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read)
            } == 0
            {
                return Err(os("WinHttpReadData"));
            }
            if read == 0 {
                return Ok(());
            }
            if let ControlFlow::Break(()) = sink.on_data(&buf[..read as usize]) {
                return Err(DownloadError::Stopped);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct Nothing;
    impl DownloadSink for Nothing {
        fn on_response(&mut self, _: Option<u64>) -> ControlFlow<()> {
            panic!("no response expected")
        }
        fn on_data(&mut self, _: &[u8]) -> ControlFlow<()> {
            panic!("no data expected")
        }
    }

    #[test]
    fn refuses_plain_http_before_any_network_call() {
        let request = DownloadRequest {
            url: "http://huggingface.co/a",
            timeout: Duration::from_secs(1),
        };
        assert_eq!(
            WinHttpDownloader::new().download(&request, &mut Nothing),
            Err(DownloadError::InsecureUrl)
        );
    }
}
