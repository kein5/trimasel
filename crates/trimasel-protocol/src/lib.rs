//! TRIMASEL's local protocol for ASTAROT mode (design Section 4.5, D3).
//!
//! ASTAROT (or any other app with a thin receiver) connects to TRIMASEL's
//! local endpoint, sends `open_keyboard` with the field's text and cursor,
//! and receives `commit` messages with the typed text. This crate holds:
//!
//! - [`message`]: the `v1` message set and its JSON encoding.
//! - [`frame`]: newline-delimited JSON framing over any byte stream.
//! - [`server`]: [`ProtocolServer`], the session state machine over a
//!   [`trimasel_conversion::ConversionEngine`], with no I/O.
//! - [`runtime`]: [`ServerRuntime`], which runs the server over a platform
//!   [`trimasel_platform::IpcListener`].
//! - [`client`]: [`ProtocolClient`] for the standalone test client and tests.
//! - [`local`]: the platform endpoint (Windows Named Pipe, or a Unix domain
//!   socket on other systems).
//! - [`testing`]: a composing test engine that records what reached it.
//!
//! [`review`] uses a separate one-way endpoint. [`local`] selects an OS adapter; messages, framing, and session
//! rules carry no OS-specific code (design Section 4.7).

pub mod astarot_input;
pub mod client;
pub mod field;
pub mod frame;
pub mod local;
pub mod message;
#[cfg(any(windows, target_os = "linux"))]
pub mod review;
pub mod runtime;
pub mod server;
pub mod testing;

pub use client::{ClientSender, Incoming, ProtocolClient, RecvError};
pub use message::{ClientMessage, PROTOCOL_VERSION, ServerMessage, WireMessage};
pub use runtime::{HostCommand, HostHandle, ServerRuntime};
pub use server::{ConnId, HostEvent, Output, ProtocolServer, ServerConfig, SessionInfo};
