//! One-file HTTPS download boundary (design Sections 4.7 and 5.3).
//!
//! TRIMASEL downloads only optional model files, and only after you agree
//! in the download dialog (D2). This module decides nothing about *when* to
//! download: `trimasel-models` calls a [`Downloader`] only with a consent
//! token that the dialog's accept button creates.

use std::fmt;
use std::ops::ControlFlow;
use std::time::Duration;

/// One `GET` request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadRequest<'a> {
    /// Absolute `https://` URL. Adapters refuse every other scheme.
    pub url: &'a str,
    /// Time limit for name resolution, connecting, sending, and each read.
    pub timeout: Duration,
}

/// Receives the response of a [`DownloadRequest`].
pub trait DownloadSink {
    /// Called once after a `200` status line, with `Content-Length` when the
    /// server sent one. Return `Break` to stop before the body is read.
    fn on_response(&mut self, content_length: Option<u64>) -> ControlFlow<()>;

    /// Called for each chunk of the body. Return `Break` to stop.
    fn on_data(&mut self, chunk: &[u8]) -> ControlFlow<()>;
}

/// Errors from one download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadError {
    /// The URL is not an absolute `https://` URL with a host.
    InsecureUrl,
    /// The server answered with a status other than `200`.
    HttpStatus(u16),
    /// The sink returned `Break`.
    Stopped,
    /// A step did not finish within the time limit.
    Timeout,
    /// Any other network or OS failure (OS error code and context).
    Io { code: i32, context: &'static str },
    /// This platform has no HTTPS adapter yet.
    Unsupported,
}

impl fmt::Display for DownloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InsecureUrl => f.write_str("download URL is not an https:// URL"),
            Self::HttpStatus(code) => write!(f, "server answered HTTP {code}"),
            Self::Stopped => f.write_str("download stopped"),
            Self::Timeout => f.write_str("download timed out"),
            Self::Io { code, context } => write!(f, "network error {code} in {context}"),
            Self::Unsupported => f.write_str("downloads are not available on this platform"),
        }
    }
}

impl std::error::Error for DownloadError {}

/// Streams one HTTPS response body to a [`DownloadSink`].
///
/// Adapters follow redirects only to other `https://` URLs, use the system
/// proxy settings, send no cookies or credentials, and send nothing but the
/// request line and standard headers.
pub trait Downloader {
    /// Performs `request` and streams the body to `sink`. Returns
    /// [`DownloadError::Stopped`] when the sink returned `Break`.
    fn download(
        &self,
        request: &DownloadRequest<'_>,
        sink: &mut dyn DownloadSink,
    ) -> Result<(), DownloadError>;
}

/// Parts of an `https://` URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpsUrl<'a> {
    /// Host name or IP literal (IPv6 without brackets).
    pub host: &'a str,
    /// Port (443 unless the URL names one).
    pub port: u16,
    /// Path and query, starting with `/`. The fragment is dropped.
    pub path_and_query: &'a str,
}

fn parse_port(port: &str) -> Option<u16> {
    if !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    port.parse().ok()
}

/// Splits an absolute `https://` URL. Returns `None` for other schemes,
/// control characters or whitespace, user information, malformed hosts, or
/// an invalid port.
pub fn parse_https_url(url: &str) -> Option<HttpsUrl<'_>> {
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let scheme_end = url.find("://")?;
    if !url[..scheme_end].eq_ignore_ascii_case("https") {
        return None;
    }
    let rest = &url[scheme_end + 3..];
    let rest = rest.split('#').next().unwrap_or_default();
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(authority_end);
    if authority.is_empty() || authority.contains(['@', '\\']) {
        return None;
    }
    let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
        let close = v6.find(']')?;
        let host = &v6[..close];
        host.parse::<std::net::Ipv6Addr>().ok()?;
        let after = &v6[close + 1..];
        let port = match after.strip_prefix(':') {
            Some(p) => parse_port(p)?,
            None if after.is_empty() => 443,
            None => return None,
        };
        (host, port)
    } else {
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) => (h, parse_port(p)?),
            None => (authority, 443),
        };
        if host.contains([':', '[', ']']) {
            return None;
        }
        (host, port)
    };
    if host.is_empty() || port == 0 {
        return None;
    }
    let path_and_query = match tail {
        "" => "/",
        // A query without a path (`https://host?q`) is not used by TRIMASEL.
        t if t.starts_with('?') => return None,
        t => t,
    };
    Some(HttpsUrl {
        host,
        port,
        path_and_query,
    })
}

/// Stand-in for platforms without an HTTPS adapter. Every call fails with
/// [`DownloadError::Unsupported`] before any network activity.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnsupportedDownloader;

impl Downloader for UnsupportedDownloader {
    fn download(
        &self,
        _request: &DownloadRequest<'_>,
        _sink: &mut dyn DownloadSink,
    ) -> Result<(), DownloadError> {
        Err(DownloadError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pinned_model_url() {
        let u = parse_https_url(
            "https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf/resolve/ef3e66e3665fe6a19598e6578e9b88a994b647fd/ggml-model-Q5_K_M.gguf",
        )
        .unwrap();
        assert_eq!(u.host, "huggingface.co");
        assert_eq!(u.port, 443);
        assert_eq!(
            u.path_and_query,
            "/Miwa-Keita/zenz-v3.2-small-gguf/resolve/ef3e66e3665fe6a19598e6578e9b88a994b647fd/ggml-model-Q5_K_M.gguf"
        );
    }

    #[test]
    fn parses_ports_queries_fragments_and_ipv6() {
        let u = parse_https_url("HTTPS://example.org:8443/a?b=c#frag").unwrap();
        assert_eq!(
            (u.host, u.port, u.path_and_query),
            ("example.org", 8443, "/a?b=c")
        );
        let u = parse_https_url("https://example.org").unwrap();
        assert_eq!(u.path_and_query, "/");
        let u = parse_https_url("https://[::1]:9/x").unwrap();
        assert_eq!((u.host, u.port, u.path_and_query), ("::1", 9, "/x"));
    }

    #[test]
    fn rejects_signed_ports_for_hosts_and_ipv6() {
        for url in ["https://example.org:+443/a", "https://[::1]:+443/a"] {
            assert_eq!(parse_https_url(url), None, "{url}");
        }
        assert_eq!(
            parse_https_url("https://example.org:00443/a").unwrap().port,
            443
        );
    }

    #[test]
    fn refuses_non_https_and_odd_urls() {
        for url in [
            "http://huggingface.co/model.gguf",
            "ftp://example.org/a",
            "huggingface.co/model.gguf",
            "https:///path",
            "https://user:pass@example.org/a",
            "https://example.org:0/a",
            "https://example.org:99999/a",
            "https://example.org?x=1",
            "https://[::1/a",
        ] {
            assert_eq!(parse_https_url(url), None, "{url}");
        }
    }

    #[test]
    fn rejects_embedded_nuls_before_passing_strings_to_windows() {
        for url in [
            "https://example.org\0.invalid/a",
            "https://example.org/a\0b",
            "https://example.org/a?q=x\0y",
        ] {
            assert_eq!(parse_https_url(url), None, "{url:?}");
        }
        let url = parse_https_url("https://example.org/a%00b").unwrap();
        assert_eq!(url.path_and_query, "/a%00b");
    }

    #[test]
    fn rejects_control_chars_whitespace_and_malformed_authorities() {
        for url in [
            " https://example.org/a",
            "https://example.org/a ",
            "https://example.org/a\r\nX-Injected: 1",
            "https://example.org/a\nb",
            "https://example.org/a\rb",
            "https://example.org/a\tb",
            "https://example.org/a\x7fb",
            "https://example.org/a b",
            "https://ex ample.org/a",
            "https://example.org/a#frag\n",
            "https://example.org/a#frag\0",
            "https://user@example.org/a",
            "https://evil.example\\trusted.example/a",
            "https://example.org\\a",
            "https://a:b:443/a",
            "https://::1/a",
            "https://a[b/a",
            "https://a[b]/a",
            "https://example.org]/a",
            "https://[]/a",
            "https://[example.org]/a",
            "https://[::1::2]/a",
            "https://[::1]x/a",
            "https://[::1]:/a",
        ] {
            assert_eq!(parse_https_url(url), None, "{url:?}");
        }
        let v6_default = parse_https_url("https://[::1]/a").unwrap();
        assert_eq!(
            (v6_default.host, v6_default.port, v6_default.path_and_query),
            ("::1", 443, "/a")
        );
        let v6 = parse_https_url("https://[2001:db8::1]:8443/a").unwrap();
        assert_eq!(
            (v6.host, v6.port, v6.path_and_query),
            ("2001:db8::1", 8443, "/a")
        );
        let encoded = parse_https_url("https://example.org/a%20b%0d%0a").unwrap();
        assert_eq!(encoded.path_and_query, "/a%20b%0d%0a");
    }

    #[test]
    fn unsupported_downloader_never_calls_the_sink() {
        struct Panics;
        impl DownloadSink for Panics {
            fn on_response(&mut self, _: Option<u64>) -> ControlFlow<()> {
                panic!("no response expected")
            }
            fn on_data(&mut self, _: &[u8]) -> ControlFlow<()> {
                panic!("no data expected")
            }
        }
        let request = DownloadRequest {
            url: "https://example.org/a",
            timeout: Duration::from_secs(1),
        };
        assert_eq!(
            UnsupportedDownloader.download(&request, &mut Panics),
            Err(DownloadError::Unsupported)
        );
    }
}
