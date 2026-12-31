//! ASTAROT Protocol 2. Each confirmation gets a fresh, receiver-first exchange.
#[derive(Debug, PartialEq, Eq)]
pub enum Admission {
    Unavailable,
    Accepted,
    Rejected,
    /// Once writing starts, losing the reply cannot rule out admission.
    Unknown,
}

#[cfg(windows)]
pub use wire::send;

#[cfg(any(windows, test))]
mod wire {
    use super::Admission;
    use serde::{Deserialize, Serialize};
    use std::io::{Read, Write};

    #[derive(Deserialize)]
    struct Greeting {
        protocol: u32,
        ready: bool,
        nonce: String,
    }

    #[derive(Serialize)]
    struct Input<'a> {
        kind: &'static str,
        text: &'a str,
    }

    #[derive(Deserialize)]
    struct Reply {
        ok: bool,
    }

    fn receive<T: serde::de::DeserializeOwned>(stream: &mut impl Read) -> Option<T> {
        let mut frame = [0; 1025];
        let mut used = 0;
        while used < frame.len() {
            let n = stream.read(&mut frame[used..]).ok()?;
            if n == 0 {
                return None;
            }
            let end = used + n;
            if frame[used..end].contains(&b'\n') {
                return frame[..end]
                    .strip_suffix(b"\n")
                    .and_then(|bytes| serde_json::from_slice(bytes).ok());
            }
            used = end;
        }
        None
    }

    fn matches_nonce(expected: &[u8], actual: &[u8]) -> bool {
        if expected.len() != 32
            || actual.len() != 32
            || !expected
                .iter()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return false;
        }
        let mut diff = 0;
        for i in 0..32 {
            diff |= std::hint::black_box(expected[i] ^ actual[i]);
        }
        diff == 0
    }

    fn exchange(stream: &mut (impl Read + Write), nonce: &[u8], text: &str) -> Admission {
        if text.len() > 256 * 1024 || text.trim().is_empty() || text.contains('\0') {
            return Admission::Unavailable;
        }
        let Some(hello) = receive::<Greeting>(stream) else {
            return Admission::Unavailable;
        };
        if hello.protocol != 2 || !hello.ready || !matches_nonce(nonce, hello.nonce.as_bytes()) {
            return Admission::Unavailable;
        }
        let Ok(mut frame) = serde_json::to_vec(&Input {
            kind: "input",
            text,
        }) else {
            return Admission::Unavailable;
        };
        if frame.len() > 256 * 1024 {
            return Admission::Unavailable;
        }
        frame.push(b'\n');
        if stream.write_all(&frame).is_err() {
            return Admission::Unknown;
        }
        match receive::<Reply>(stream) {
            Some(Reply { ok: true }) => Admission::Accepted,
            Some(Reply { ok: false }) => Admission::Rejected,
            None => Admission::Unknown,
        }
    }

    #[cfg(windows)]
    pub fn send(text: &str) -> Admission {
        use std::{
            path::{Component, PathBuf, Prefix},
            time::Duration,
        };
        use trimasel_platform::windows::{NamedPipeStream, current_user_sid};
        let Some(root) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
            return Admission::Unavailable;
        };
        if !root.is_absolute()
            || !matches!(root.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        {
            return Admission::Unavailable;
        }
        let Ok(file) = std::fs::File::open(root.join(r"ASTAROT\trimasel-input.nonce")) else {
            return Admission::Unavailable;
        };
        let mut nonce = Vec::new();
        if file.take(33).read_to_end(&mut nonce).is_err() || nonce.len() != 32 {
            return Admission::Unavailable;
        }
        let Ok(sid) = current_user_sid() else {
            return Admission::Unavailable;
        };
        let endpoint = format!(r"\\.\pipe\astarot-trimasel-input-{sid}");
        let Ok(mut pipe) = NamedPipeStream::connect_for_exchange(&endpoint, Duration::from_secs(1))
        else {
            return Admission::Unavailable;
        };
        exchange(&mut pipe, &nonce, text)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::io::{self, Cursor};
        const NONCE: &str = "0123456789abcdef0123456789abcdef";

        struct Peer {
            incoming: Cursor<Vec<u8>>,
            sent: Vec<u8>,
        }
        impl Read for Peer {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.incoming.read(&mut buf[..1])
            }
        }
        impl Write for Peer {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.sent.extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        fn peer(reply: &str) -> Peer {
            let hello = serde_json::json!({"protocol":2,"ready":true,"nonce":NONCE});
            Peer {
                incoming: Cursor::new(format!("{hello}\n{reply}").into_bytes()),
                sent: vec![],
            }
        }

        #[test]
        fn one_frame_even_if_reply_is_lost_or_rejected() {
            for (reply, expected) in [
                ("{\"ok\":true}\n", Admission::Accepted),
                ("{\"ok\":false,\"reason\":\"busy\"}\n", Admission::Rejected),
                ("{\"ok\":true}", Admission::Unknown),
                ("", Admission::Unknown),
            ] {
                let mut p = peer(reply);
                let text = "\u{8d64}\n\"quoted\"";
                assert_eq!(exchange(&mut p, NONCE.as_bytes(), text), expected);
                assert_eq!(p.sent.iter().filter(|&&b| b == b'\n').count(), 1);
                assert_eq!(
                    serde_json::from_slice::<serde_json::Value>(&p.sent).unwrap(),
                    serde_json::json!({"kind":"input","text":text})
                );
            }
        }

        #[test]
        fn unverified_greetings_never_receive_text() {
            for hello in [
                serde_json::json!({"protocol":1,"ready":true,"nonce":NONCE}),
                serde_json::json!({"protocol":2,"ready":false,"nonce":NONCE}),
                serde_json::json!({"protocol":2,"ready":true}),
                serde_json::json!({"protocol":2,"ready":true,"nonce":"a".repeat(32)}),
            ] {
                let mut p = peer("");
                p.incoming = Cursor::new(format!("{hello}\n").into_bytes());
                assert_eq!(
                    exchange(&mut p, NONCE.as_bytes(), "secret"),
                    Admission::Unavailable
                );
                assert!(p.sent.is_empty());
            }
            assert!(!matches_nonce(&[b'A'; 32], &[b'A'; 32]));
            assert!(!matches_nonce(&[b'a'; 31], &[b'a'; 31]));
        }

        #[test]
        fn limits_apply_after_escaping_and_exclude_lf() {
            for text in [" \n", "a\0b", &"\n".repeat(128 * 1024)] {
                let mut p = peer("");
                assert_eq!(
                    exchange(&mut p, NONCE.as_bytes(), text),
                    Admission::Unavailable
                );
                assert!(p.sent.is_empty());
            }
            for size in [1024, 1025] {
                let bytes = format!("{:width$}\n", r#"{"ok":true}"#, width = size);
                assert_eq!(
                    receive::<Reply>(&mut bytes.as_bytes()).is_some(),
                    size == 1024
                );
            }
        }
    }
}
