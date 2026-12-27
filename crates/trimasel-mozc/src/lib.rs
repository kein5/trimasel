//! Mozc / Mozkey session-protocol backend for TRIMASEL (design Sections
//! 4.3 and 4.4, D9, D14).
//!
//! [`MozcIpcBackend`] implements [`trimasel_conversion::ConversionEngine`]
//! over Mozc's `commands.proto` protocol, with a separate `mozc_server.exe`
//! child process kept in a platform process group. Mozkey and upstream
//! `google/mozc` use the same code path; Mozkey's Zenz settings sit behind
//! [`trimasel_conversion::ZenzExtension`].

mod backend;
mod local_zenz;
pub use local_zenz::SCORER as LOCAL_ZENZ_SCORER;
mod mapping;
pub mod proto;

#[cfg(windows)]
pub use backend::WindowsMozcBackend;
pub use backend::{
    IPC_PROTOCOL_VERSION, ISOLATED_PIPE_PREFIX, LAUNCHER_EXE, MozcBackendConfig, MozcIpcBackend,
    ZENZ_MODEL_ENV,
};
