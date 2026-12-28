//! ADR-041. One final text per connection, independent of field sessions.
use crate::local::{LocalListener, LocalStream};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};
use trimasel_platform::{IpcListener, IpcStream};
const MAX: u64 = 256 * 1024;
const LIMIT: Duration = Duration::from_secs(1);

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    kind: String,
    text: String,
}

fn exchange(
    stream: &mut LocalStream,
    greeting: &[u8],
    queue: &mpsc::SyncSender<String>,
    deadline: Instant,
) -> io::Result<()> {
    stream.write_all(greeting)?;
    let mut frame = Vec::new();
    BufReader::new(stream.take(MAX + 1)).read_until(b'\n', &mut frame)?;
    let accepted = frame.last() == Some(&b'\n')
        && serde_json::from_slice::<Request>(&frame).is_ok_and(|r| {
            r.kind == "review"
                && !r.text.is_empty()
                && Instant::now() < deadline
                && queue.try_send(r.text).is_ok()
        });
    stream.write_all(if accepted {
        b"{\"ok\":true}\n"
    } else {
        b"{\"ok\":false}\n"
    })
}

fn serve(mut stream: LocalStream, greeting: &[u8], queue: &mpsc::SyncSender<String>) {
    #[cfg(target_os = "linux")]
    if !stream.same_user() {
        return;
    }
    let Ok(cancel) = stream.try_clone() else {
        return;
    };
    let deadline = Instant::now() + LIMIT;
    // One deadline covers the whole exchange, even for a trickling writer.
    let (done, wait) = mpsc::channel::<()>();
    thread::scope(|scope| {
        let timer = thread::Builder::new().spawn_scoped(scope, move || {
            if matches!(
                wait.recv_timeout(deadline.saturating_duration_since(Instant::now())),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                cancel.shutdown();
            }
        });
        if timer.is_ok() {
            let _ = exchange(&mut stream, greeting, queue, deadline);
        }
        drop(done);
    });
}

#[derive(Debug)]
pub struct ReviewServer {
    worker: Option<thread::JoinHandle<()>>,
    #[cfg(windows)]
    _nonce: trimasel_platform::windows::ReviewNonce,
    listener: Arc<LocalListener>,
}

impl ReviewServer {
    /// Keep the returned guard alive while the overlay accepts reviews.
    pub fn start() -> io::Result<(Self, mpsc::Receiver<String>)> {
        #[cfg(target_os = "linux")]
        {
            let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or(io::ErrorKind::NotFound)?;
            Self::listen(trimasel_platform::unix::bind_review(runtime.as_ref())?)
        }
        #[cfg(windows)]
        {
            use std::path::{Component, Prefix};
            let root = trimasel_platform::StoragePaths::for_current_user()?.root;
            if !matches!(root.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
            {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let sid = trimasel_platform::windows::current_user_sid()?;
            let listener = crate::local::bind(&format!(r"\\.\pipe\trimasel-astarot-{sid}"))
                .map_err(io::Error::other)?;
            Self::listen(
                listener,
                trimasel_platform::windows::ReviewNonce::publish(&root)?,
            )
        }
    }

    fn listen(
        listener: LocalListener,
        #[cfg(windows)] nonce: trimasel_platform::windows::ReviewNonce,
    ) -> io::Result<(Self, mpsc::Receiver<String>)> {
        #[cfg(windows)]
        let greeting = format!(
            "{{\"protocol\":1,\"ready\":true,\"nonce\":\"{}\"}}\n",
            nonce.value
        );
        #[cfg(target_os = "linux")]
        let greeting = "{\"protocol\":1,\"ready\":true}\n";
        let listener = Arc::new(listener);
        let endpoint = listener.clone();
        let (tx, rx) = mpsc::sync_channel(8);
        let worker = thread::Builder::new()
            .name("review".into())
            .spawn(move || {
                while let Ok(stream) = endpoint.accept() {
                    serve(stream, greeting.as_bytes(), &tx);
                }
            })?;
        Ok((
            Self {
                worker: Some(worker),
                #[cfg(windows)]
                _nonce: nonce,
                listener,
            },
            rx,
        ))
    }
}
impl Drop for ReviewServer {
    fn drop(&mut self) {
        self.listener.close();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local;
    use std::fs;

    #[test]
    fn one_frame_per_connection_with_bounded_admission() {
        let root = std::env::temp_dir().join(format!("tr-review-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        #[cfg(target_os = "linux")]
        let (server, rx) = {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            let dir = root.join("trimasel");
            fs::create_dir(&dir).unwrap();
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
            assert!(trimasel_platform::unix::bind_review(&root).is_err());
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
            let listener = trimasel_platform::unix::bind_review(&root).unwrap();
            assert_eq!(
                dir.join("astarot.sock").metadata().unwrap().mode() & 0o777,
                0o600
            );
            ReviewServer::listen(listener).unwrap()
        };
        #[cfg(windows)]
        let (server, rx) = {
            let listener =
                local::bind(&format!(r"\\.\pipe\tr-review-{}", std::process::id())).unwrap();
            fs::write(root.join("astarot.nonce"), "stale").unwrap();
            let nonce = trimasel_platform::windows::ReviewNonce::publish(&root).unwrap();
            assert_eq!(nonce.value.len(), 32);
            assert!(
                nonce
                    .value
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            );
            assert_eq!(
                fs::read_to_string(root.join("astarot.nonce")).unwrap(),
                nonce.value
            );
            ReviewServer::listen(listener, nonce).unwrap()
        };
        let connect = || {
            let mut client = BufReader::new(
                local::connect(server.listener.endpoint(), Duration::from_secs(3)).unwrap(),
            );
            let mut hello = String::new();
            client.read_line(&mut hello).unwrap();
            assert!(hello.ends_with('\n') && hello.len() <= 1025);
            let msg: serde_json::Value = serde_json::from_str(&hello).unwrap();
            assert_eq!(msg["protocol"], 1);
            assert_eq!(msg["ready"], true);
            #[cfg(windows)]
            assert_eq!(msg["nonce"], server._nonce.value);
            #[cfg(target_os = "linux")]
            assert!(msg.get("nonce").is_none());
            client
        };
        let send = |bytes: &[u8], accepted: bool| {
            let mut client = connect();
            client.get_mut().write_all(bytes).unwrap();
            let mut reply = String::new();
            client.read_line(&mut reply).unwrap();
            assert_eq!(reply, format!("{{\"ok\":{accepted}}}\n"));
        };
        drop(connect());
        send(b"\xff\n", false);
        send(b"{\"kind\":\"open_keyboard\",\"text\":\"x\"}\n", false);
        send(
            b"{\"kind\":\"review\",\"text\":\"x\",\"submit\":true}\n",
            false,
        );
        send(b"{\"kind\":\"review\",\"text\":\"\"}\n", false);
        let frame = |s: &str| format!("{{\"kind\":\"review\",\"text\":\"{s}\"}}\n");
        let len = MAX as usize + 1 - frame("").len();
        send(&vec![b' '; MAX as usize + 1], false);
        send(frame(&"a".repeat(len)).as_bytes(), true);
        assert_eq!(rx.try_recv().unwrap().len(), len);
        let line = frame(" 日本語💬\\n/command ");
        send(format!("{line}{line}").as_bytes(), true);
        assert_eq!(rx.try_recv().unwrap(), " 日本語💬\n/command ");
        assert!(rx.try_recv().is_err());
        for _ in 0..8 {
            send(line.as_bytes(), true);
        }
        send(line.as_bytes(), false);
        drop(rx);
        send(line.as_bytes(), false);
        drop(server);
        assert!(!root.join("astarot.nonce").exists());
        assert!(!root.join("trimasel/astarot.sock").exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn missing_lf_and_silent_clients_never_enqueue() {
        use std::os::unix::net::UnixStream;
        let (tx, rx) = mpsc::sync_channel(1);
        for eof in [true, false] {
            let path = std::env::temp_dir().join(format!("tr-partial-{}.sock", std::process::id()));
            let listener = local::bind(path.to_str().unwrap()).unwrap();
            let mut client = UnixStream::connect(path).unwrap();
            let worker = thread::spawn(move || {
                client
                    .write_all(br#"{"kind":"review","text":"x"}"#)
                    .unwrap();
                if eof {
                    client.shutdown(std::net::Shutdown::Write).unwrap();
                }
                let mut reply = String::new();
                client.read_to_string(&mut reply).unwrap();
                if eof {
                    assert_eq!(reply, "{\"ok\":false}\n");
                }
            });
            serve(listener.accept().unwrap(), b"", &tx);
            worker.join().unwrap();
            assert!(rx.try_recv().is_err());
        }
    }
}
