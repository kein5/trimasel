//! Newline-delimited JSON framing (design Section 4.5, "Transport and
//! framing").
//!
//! One frame is one UTF-8 JSON object followed by `\n`. JSON escapes
//! newlines inside strings, so a frame never contains a raw newline. A
//! trailing `\r` is tolerated and empty lines are skipped. A malformed frame
//! affects only itself: the reader resynchronizes at the next newline. The
//! framing has no OS-specific code; any byte stream works under it.

use std::io::{self, Read, Write};

/// Largest frame accepted, in bytes, without the newline.
pub const MAX_FRAME_BYTES: usize = 1024 * 1024;

const READ_CHUNK: usize = 8 * 1024;

/// A frame that could not be read.
#[derive(Debug)]
pub enum FrameError {
    /// The frame exceeded the size limit. The rest of it is skipped.
    TooLarge,
    /// The frame is not valid UTF-8.
    InvalidUtf8,
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => write!(f, "frame exceeds {MAX_FRAME_BYTES} bytes"),
            Self::InvalidUtf8 => f.write_str("frame is not valid UTF-8"),
        }
    }
}

impl std::error::Error for FrameError {}

/// Splits a byte stream into frames.
#[derive(Debug)]
pub struct FrameReader<R> {
    inner: R,
    buf: Vec<u8>,
    /// Bytes of `buf` already searched for a newline.
    scanned: usize,
    max: usize,
    /// Skipping the rest of an oversized frame.
    discarding: bool,
    eof: bool,
}

impl<R: Read> FrameReader<R> {
    pub fn new(inner: R) -> Self {
        Self::with_limit(inner, MAX_FRAME_BYTES)
    }

    /// A reader with a custom frame size limit (for tests).
    pub fn with_limit(inner: R, max: usize) -> Self {
        Self {
            inner,
            buf: Vec::new(),
            scanned: 0,
            max,
            discarding: false,
            eof: false,
        }
    }

    /// Next frame. `Ok(None)` at the end of the stream; `Err` only for I/O
    /// errors. Frame-level problems come back as `Ok(Some(Err(_)))`, and the
    /// reader can continue.
    pub fn next_frame(&mut self) -> io::Result<Option<Result<String, FrameError>>> {
        loop {
            if let Some(pos) = self.buf[self.scanned..].iter().position(|&b| b == b'\n') {
                let end = self.scanned + pos;
                let line: Vec<u8> = self.buf.drain(..=end).collect();
                self.scanned = 0;
                if self.discarding {
                    self.discarding = false;
                    continue;
                }
                if let Some(frame) = self.finish(&line[..line.len() - 1]) {
                    return Ok(Some(frame));
                }
                continue;
            }
            self.scanned = self.buf.len();
            // A trailing CR may be the first half of a split CRLF.
            if self.buf.strip_suffix(b"\r").unwrap_or(&self.buf).len() > self.max {
                self.buf.clear();
                self.scanned = 0;
                if !self.discarding {
                    self.discarding = true;
                    return Ok(Some(Err(FrameError::TooLarge)));
                }
            }
            if self.eof {
                let rest = std::mem::take(&mut self.buf);
                self.scanned = 0;
                if self.discarding {
                    self.discarding = false;
                    return Ok(None);
                }
                if rest.len() > self.max {
                    return Ok(Some(Err(FrameError::TooLarge)));
                }
                return Ok(self.finish(&rest));
            }
            let mut chunk = [0u8; READ_CHUNK];
            match self.inner.read(&mut chunk) {
                Ok(0) => self.eof = true,
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// Turns one line (without `\n`) into a frame; `None` for blank lines.
    fn finish(&self, line: &[u8]) -> Option<Result<String, FrameError>> {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.len() > self.max {
            return Some(Err(FrameError::TooLarge));
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            return None;
        }
        Some(String::from_utf8(line.to_vec()).map_err(|_| FrameError::InvalidUtf8))
    }
}

pub(crate) fn frame_bytes(frame: &str) -> io::Result<Vec<u8>> {
    if frame.contains('\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a frame cannot contain a raw newline",
        ));
    }
    if frame.as_bytes().iter().all(u8::is_ascii_whitespace) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a frame cannot be empty or contain only ASCII whitespace",
        ));
    }
    let mut bytes = Vec::with_capacity(frame.len() + 1);
    bytes.extend_from_slice(frame.as_bytes());
    bytes.push(b'\n');
    Ok(bytes)
}

/// Writes and flushes one frame. Returns `InvalidInput` before writing if the
/// frame is empty, contains only ASCII whitespace, or contains a raw LF.
pub fn write_frame<W: Write>(out: &mut W, frame: &str) -> io::Result<()> {
    out.write_all(&frame_bytes(frame)?)?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reader that returns its data in small pieces.
    struct Trickle<'a>(&'a [u8], usize);

    impl Read for Trickle<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.1.min(self.0.len()).min(buf.len());
            buf[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }

    fn frames(input: &[u8], max: usize, piece: usize) -> Vec<Result<String, String>> {
        let mut r = FrameReader::with_limit(Trickle(input, piece), max);
        let mut out = Vec::new();
        while let Some(f) = r.next_frame().unwrap() {
            out.push(f.map_err(|e| e.to_string()));
        }
        out
    }

    #[test]
    fn splits_lines_across_reads() {
        for piece in [1, 3, 1000] {
            let got = frames(
                b"{\"a\":1}\n\r\n{\"b\":\"\xe3\x81\x82\"}\r\n{\"c\":3}",
                64,
                piece,
            );
            assert_eq!(
                got,
                vec![
                    Ok("{\"a\":1}".to_owned()),
                    Ok("{\"b\":\"あ\"}".to_owned()),
                    Ok("{\"c\":3}".to_owned()),
                ],
                "piece {piece}"
            );
        }
    }

    #[test]
    fn crlf_at_the_limit_is_independent_of_read_boundaries() {
        for piece in 1..=4 {
            assert_eq!(
                frames(b"{}\r\n", 2, piece),
                [Ok("{}".into())],
                "piece {piece}"
            );
            // A CR inside the payload still counts toward the limit.
            let got = frames(b"{}\rx\r\n[]\r\n", 2, piece);
            assert_eq!(got.len(), 2);
            assert!(got[0].is_err());
            assert_eq!(got[1], Ok("[]".into()));
        }
    }

    #[test]
    fn final_cr_without_lf_counts_toward_the_frame_limit() {
        for piece in 1..=4 {
            for input in [b"{}\r", b"  \r"] {
                let mut reader = FrameReader::with_limit(Trickle(input, piece), 2);
                assert!(
                    matches!(
                        reader.next_frame().unwrap(),
                        Some(Err(FrameError::TooLarge))
                    ),
                    "piece {piece}"
                );
                assert!(reader.next_frame().unwrap().is_none());
            }
            assert_eq!(frames(b"{}\r", 3, piece), [Ok("{}".into())]);
        }
    }

    #[test]
    fn whitespace_lines_obey_the_same_limit_across_reads() {
        let input = b"  \r\n   \r\n{}\n";
        for piece in 1..=input.len() {
            let mut reader = FrameReader::with_limit(Trickle(input, piece), 2);
            assert!(
                matches!(
                    reader.next_frame().unwrap(),
                    Some(Err(FrameError::TooLarge))
                ),
                "piece {piece}"
            );
            assert!(matches!(reader.next_frame().unwrap(), Some(Ok(line)) if line == "{}"));
            assert!(reader.next_frame().unwrap().is_none());
        }
    }

    #[test]
    fn oversized_frame_is_reported_once_and_skipped() {
        let mut input = vec![b'x'; 100];
        input.extend_from_slice(b"\n{\"ok\":1}\n");
        for piece in [1, 7, 1000] {
            let got = frames(&input, 16, piece);
            assert_eq!(got.len(), 2, "piece {piece}: {got:?}");
            assert!(got[0].is_err());
            assert_eq!(got[1], Ok("{\"ok\":1}".to_owned()));
        }
    }

    #[test]
    fn invalid_utf8_affects_only_its_frame() {
        let got = frames(b"\xff\xfe\n{}\n", 64, 1000);
        assert_eq!(got.len(), 2);
        assert!(got[0].is_err());
        assert_eq!(got[1], Ok("{}".to_owned()));
    }

    #[test]
    fn write_frame_rejects_raw_newlines_before_writing() {
        let mut out = Vec::new();
        for frame in ["{}\n{}", "{}\r\n", "\n{}"] {
            let err = write_frame(&mut out, frame).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
            assert!(out.is_empty());
        }
        write_frame(&mut out, r#"{"text":"a\nb"}"#).unwrap();
        assert_eq!(out, b"{\"text\":\"a\\nb\"}\n");
    }

    #[test]
    fn write_frame_rejects_lines_the_reader_would_skip() {
        let mut out = Vec::new();
        for frame in ["", " ", "\t\r", " \x0c "] {
            let err = write_frame(&mut out, frame).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
            assert!(out.is_empty());
        }
        write_frame(&mut out, " \t{} \r").unwrap();
        assert_eq!(out, b" \t{} \r\n");
    }

    #[test]
    fn write_frame_appends_newline() {
        let mut out = Vec::new();
        write_frame(&mut out, "{}").unwrap();
        assert_eq!(out, b"{}\n");
    }

    #[test]
    fn limit_counts_bytes_and_recovers_before_an_unterminated_last_frame() {
        for piece in [1, 3, 64] {
            let got = frames("あ\nあ!\nい".as_bytes(), 3, piece);
            assert_eq!(got.len(), 3);
            assert_eq!(got[0], Ok("あ".into()));
            assert!(got[1].is_err());
            assert_eq!(got[2], Ok("い".into()));
        }
    }

    #[test]
    fn oversized_tail_at_eof_reports_one_error() {
        let mut reader = FrameReader::with_limit(Trickle(b"abcdef", 1), 2);
        assert!(matches!(
            reader.next_frame().unwrap(),
            Some(Err(FrameError::TooLarge))
        ));
        assert!(reader.next_frame().unwrap().is_none());
        assert!(reader.next_frame().unwrap().is_none());
    }
}
