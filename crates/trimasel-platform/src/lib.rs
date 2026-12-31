//! Platform boundaries for TRIMASEL (design Section 4.7).
//!
//! The OS-independent traits live at the top level: [`IpcTransport`] for the
//! Mozc session IPC, [`IpcListener`] and [`IpcStream`] for TRIMASEL's local
//! protocol endpoint, [`ProcessSupervisor`] for child-process lifecycle,
//! [`StoragePaths`] for TRIMASEL's storage roots, [`TextEmitter`] for
//! Generic-mode text delivery, and [`Downloader`] for the optional model
//! download that you start from the consent dialog. The Windows v1 adapters
//! live in `windows`. The `unix` module holds the parts already available for a
//! future Linux build (Unix-domain-socket transports and XDG paths). A Linux
//! process supervisor, a Linux text emitter, and a Linux downloader are not
//! implemented yet.

mod download;
mod ipc;
// Win32 keyboard events as plain data; used at run time only on Windows,
// compiled everywhere so its tests run on every host.
#[cfg_attr(not(windows), allow(dead_code))]
mod key_events;
mod paths;
mod process;
mod text;

#[cfg(unix)]
pub mod unix;
#[cfg(windows)]
pub mod windows;

pub use download::{
    DownloadError, DownloadRequest, DownloadSink, Downloader, HttpsUrl, UnsupportedDownloader,
    parse_https_url,
};
pub use ipc::{IpcListener, IpcStream, IpcTransport, TransportError};
pub use paths::StoragePaths;
pub use process::{LaunchMode, LaunchSpec, Launched, ProcessSupervisor, SupervisorError};
pub use text::{ControlKey, EmitError, FocusToken, TextEmitter};
