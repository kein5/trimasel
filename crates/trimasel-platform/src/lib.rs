//! Platform boundaries for TRIMASEL (design Section 4.7).
//!
//! The OS-independent traits live at the top level: [`IpcTransport`] for the
//! Mozc session IPC, [`IpcListener`] and [`IpcStream`] for TRIMASEL's local
//! protocol endpoint, [`ProcessSupervisor`] for child-process lifecycle, and
//! [`StoragePaths`] for TRIMASEL's storage roots. The Windows v1 adapters live
//! in [`windows`]; [`unix`] holds the parts already available for a future
//! Linux build (Unix-domain-socket transports and XDG paths). A Linux process
//! supervisor is not implemented yet.

mod ipc;
mod paths;
mod process;

#[cfg(unix)]
pub mod unix;
#[cfg(windows)]
pub mod windows;

pub use ipc::{IpcListener, IpcStream, IpcTransport, TransportError};
pub use paths::StoragePaths;
pub use process::{LaunchMode, LaunchSpec, Launched, ProcessSupervisor, SupervisorError};
