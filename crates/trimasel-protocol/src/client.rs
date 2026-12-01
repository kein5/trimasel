//! A client of TRIMASEL's local protocol, for the standalone test client and
//! the transport tests. It shows what a thin receiver does; ASTAROT has its
//! own implementation and does not use this crate.

use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use trimasel_platform::IpcStream;

use crate::frame::{FrameReader, write_frame};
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

/// One connection to TRIMASEL. A reader thread decodes incoming frames and,
/// when `auto_pong` is set, answers `ping` right away.
#[derive(Debug)]
pub struct ProtocolClient<S: IpcStream> {
    writer: Arc<Mutex<S>>,
    incoming: Receiver<Incoming>,
}

impl<S: IpcStream> ProtocolClient<S> {
    pub fn new(stream: S, auto_pong: bool) -> io::Result<Self> {
        let reader = stream.try_clone()?;
        let writer = Arc::new(Mutex::new(stream));
        let (tx, incoming) = mpsc::channel();
        let pong_writer = Arc::clone(&writer);
        std::thread::Builder::new()
            .name("trimasel-ipc-client".into())
            .spawn(move || {
                let mut frames = FrameReader::new(reader);
                while let Ok(Some(frame)) = frames.next_frame() {
                    let item = match frame {
                        Ok(line) => match ServerMessage::decode(&line) {
                            Ok(m) => {
                                if let (true, ServerMessage::Ping(p)) = (auto_pong, &m) {
                                    let pong = ClientMessage::Pong(*p).encode();
                                    let mut w =
                                        pong_writer.lock().unwrap_or_else(|e| e.into_inner());
                                    let _ = write_frame(&mut *w, &pong);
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
        Ok(Self { writer, incoming })
    }

    /// A handle that can send from another thread.
    pub fn sender(&self) -> ClientSender<S> {
        ClientSender {
            writer: Arc::clone(&self.writer),
        }
    }

    /// Sends one message.
    pub fn send(&self, message: &ClientMessage) -> io::Result<()> {
        self.send_frame(&message.encode())
    }

    /// Sends one frame as given (for malformed-frame tests).
    pub fn send_frame(&self, frame: &str) -> io::Result<()> {
        let mut w = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        write_frame(&mut *w, frame)
    }

    /// Sends raw bytes (for framing tests).
    pub fn send_bytes(&self, bytes: &[u8]) -> io::Result<()> {
        let mut w = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        w.write_all(bytes)?;
        w.flush()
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
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            match self.recv(left)? {
                ServerMessage::Ping(_) => {}
                m => return Ok(m),
            }
        }
    }

    /// Closes the connection.
    pub fn close(&self) {
        self.writer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .shutdown();
    }
}

/// Sending half of a [`ProtocolClient`], usable from any thread.
#[derive(Debug)]
pub struct ClientSender<S: IpcStream> {
    writer: Arc<Mutex<S>>,
}

impl<S: IpcStream> Clone for ClientSender<S> {
    fn clone(&self) -> Self {
        Self {
            writer: Arc::clone(&self.writer),
        }
    }
}

impl<S: IpcStream> ClientSender<S> {
    /// Sends one frame as given.
    pub fn send_frame(&self, frame: &str) -> io::Result<()> {
        let mut w = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        write_frame(&mut *w, frame)
    }

    /// Closes the connection.
    pub fn close(&self) {
        self.writer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .shutdown();
    }
}

impl<S: IpcStream> Drop for ProtocolClient<S> {
    fn drop(&mut self) {
        self.close();
    }
}
