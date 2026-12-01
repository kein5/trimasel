//! Platform boundaries for TRIMASEL (design Section 4.7).
//!
//! The OS-independent traits live at the top level: [`IpcTransport`] for the
//! Mozc session IPC, [`ProcessSupervisor`] for child-process lifecycle,
//! [`StoragePaths`] for TRIMASEL's storage roots, and [`Downloader`] for the
//! optional model download that you start from the consent dialog. The
//! Windows v1 adapters live in [`windows`]; [`unix`] holds the parts already
//! available for a future Linux build (a Unix-domain-socket transport and
//! XDG paths). A Linux process supervisor and a Linux downloader are not
//! implemented yet.

mod download;
mod ipc;
mod paths;
mod process;

#[cfg(unix)]
pub mod unix;
#[cfg(windows)]
pub mod windows;

pub use download::{
    DownloadError, DownloadRequest, DownloadSink, Downloader, HttpsUrl, UnsupportedDownloader,
    parse_https_url,
};
pub use ipc::{IpcTransport, TransportError};
pub use paths::StoragePaths;
pub use process::{LaunchMode, LaunchSpec, Launched, ProcessSupervisor, SupervisorError};
