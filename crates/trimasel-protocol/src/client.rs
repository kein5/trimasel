//! A client of TRIMASEL's local protocol, for the standalone test client and
//! the transport tests. It shows what a thin receiver does; ASTAROT has its
//! own implementation and does not use this crate.

use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use trimasel_platform::IpcStream;

use crate::frame::{FrameError, FrameReader, MAX_FRAME_BYTES, frame_bytes};
use crate::message::{ClientMessage, ServerMessage, WireMessage};

/// What the client received.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    Message(ServerMessage),
    /// A frame that is not a valid server message (detail).
    Invalid(String),
    /// The server closed the connection.
    Closed,
}

/// Why [`ProtocolClient::recv`] returned no message.
#[derive(Clone, Debug, PartialEq)]
pub enum RecvError {
    Timeout,
    Closed,
    Invalid(String),
}

impl std::fmt::Display for RecvError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout => f.write_str("no message within the time limit"),
            Self::Closed => f.write_str("connection closed by TRIMASEL"),
            Self::Invalid(d) => write!(f, "invalid frame from TRIMASEL: {d}"),
        }
    }
}

impl std::error::Error for RecvError {}

/// The stream halves shared by a client, its reader thread, and its
/// senders. Both are emptied on close, so the connection's handles are
/// released and the other end sees the end of the stream.
#[derive(Debug)]
struct Shared<S> {
    /// Used for sending; held while a write is blocked.
    writer: Mutex<Option<S>>,
    /// Used only to shut the stream down, so closing never waits for a
    /// blocked write.
    closer: Mutex<Option<S>>,
}

impl<S: IpcStream> Shared<S> {
    fn write(&self, bytes: &[u8]) -> io::Result<()> {
        let mut w = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let stream = w
            .as_mut()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "connection closed"))?;
        stream.write_all(bytes)?;
        stream.flush()
    }

    fn write_frame(&self, frame: &str) -> io::Result<()> {
        if frame.strip_suffix('\r').unwrap_or(frame).len() > MAX_FRAME_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                FrameError::TooLarge,
            ));
        }
        self.write(&frame_bytes(frame)?)
    }

    fn close(&self) {
        let closer = self.closer.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(c) = closer {
            // Wakes a blocked write and the reader thread.
            c.shutdown();
        }
        self.writer.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

/// One connection to TRIMASEL. A reader thread decodes incoming frames and,
/// when `auto_pong` is set, answers `ping` right away.
#[derive(Debug)]
pub struct ProtocolClient<S: IpcStream> {
    shared: Arc<Shared<S>>,
    incoming: Receiver<Incoming>,
}

impl<S: IpcStream> ProtocolClient<S> {
    pub fn new(stream: S, auto_pong: bool) -> io::Result<Self> {
        let reader = stream.try_clone()?;
        let closer = stream.try_clone()?;
        let shared = Arc::new(Shared {
            writer: Mutex::new(Some(stream)),
            closer: Mutex::new(Some(closer)),
        });
        let (tx, incoming) = mpsc::channel();
        let pong = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("trimasel-ipc-client".into())
            .spawn(move || {
                let mut frames = FrameReader::new(reader);
                while let Ok(Some(frame)) = frames.next_frame() {
                    let item = match frame {
                        Ok(line) => match ServerMessage::decode(&line) {
                            Ok(m) => {
                                if let (true, ServerMessage::Ping(p)) = (auto_pong, &m) {
                                    let _ = pong.write_frame(&ClientMessage::Pong(*p).encode());
                                }
                                Incoming::Message(m)
                            }
                            Err(e) => Incoming::Invalid(e.detail),
                        },
                        Err(e) => Incoming::Invalid(e.to_string()),
                    };
                    if tx.send(item).is_err() {
                        return;
                    }
                }
                let _ = tx.send(Incoming::Closed);
            })?;
        Ok(Self { shared, incoming })
    }

    /// A handle that can send from another thread.
    pub fn sender(&self) -> ClientSender<S> {
        ClientSender {
            shared: Arc::clone(&self.shared),
        }
    }

    /// Sends one message.
    pub fn send(&self, message: &ClientMessage) -> io::Result<()> {
        self.send_frame(&message.encode())
    }

    /// Sends one frame without validating JSON. Returns `InvalidInput` before writing
    /// if the frame is empty, contains only ASCII whitespace, contains a raw LF,
    /// or exceeds [`MAX_FRAME_BYTES`] excluding one optional trailing CR.
    pub fn send_frame(&self, frame: &str) -> io::Result<()> {
        self.shared.write_frame(frame)
    }

    /// Sends raw bytes (for framing tests).
    pub fn send_bytes(&self, bytes: &[u8]) -> io::Result<()> {
        self.shared.write(bytes)
    }

    /// Next item, or `None` after `timeout`.
    pub fn next(&self, timeout: Duration) -> Option<Incoming> {
        match self.incoming.recv_timeout(timeout) {
            Ok(i) => Some(i),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(Incoming::Closed),
        }
    }

    /// Next valid server message.
    pub fn recv(&self, timeout: Duration) -> Result<ServerMessage, RecvError> {
        match self.next(timeout) {
            Some(Incoming::Message(m)) => Ok(m),
            Some(Incoming::Invalid(d)) => Err(RecvError::Invalid(d)),
            Some(Incoming::Closed) => Err(RecvError::Closed),
            None => Err(RecvError::Timeout),
        }
    }

    /// Next message that is not a `ping` (pings are answered automatically
    /// when `auto_pong` is set).
    pub fn recv_skipping_pings(&self, timeout: Duration) -> Result<ServerMessage, RecvError> {
        let start = std::time::Instant::now();
        loop {
            let left = timeout.saturating_sub(start.elapsed());
            match self.recv(left)? {
                ServerMessage::Ping(_) => {}
                m => return Ok(m),
            }
        }
    }

    /// Closes the connection. A blocked send returns an error, and TRIMASEL
    /// sees the end of the stream once the reader thread has stopped.
    pub fn close(&self) {
        self.shared.close();
    }
}

/// Sending half of a [`ProtocolClient`], usable from any thread.
#[derive(Debug)]
pub struct ClientSender<S: IpcStream> {
    shared: Arc<Shared<S>>,
}

impl<S: IpcStream> Clone for ClientSender<S> {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
        }
    }
}

impl<S: IpcStream> ClientSender<S> {
    /// Sends one frame without validating JSON. Returns `InvalidInput` before writing
    /// if the frame is empty, contains only ASCII whitespace, contains a raw LF,
    /// or exceeds [`MAX_FRAME_BYTES`] excluding one optional trailing CR.
    pub fn send_frame(&self, frame: &str) -> io::Result<()> {
        self.shared.write_frame(frame)
    }

    /// Closes the connection.
    pub fn close(&self) {
        self.shared.close();
    }
}

impl<S: IpcStream> Drop for ProtocolClient<S> {
    fn drop(&mut self) {
        self.close();
    }
}
