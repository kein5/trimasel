//! OpenVR implementation of TRIMASEL's [`trimasel_vr::VrBackend`] (D16,
//! design Section 4.2).
//!
//! `openvr_api` is loaded at run time from the SteamVR installation
//! ([`locate`]); TRIMASEL installs no SteamVR driver and ships no OpenVR
//! binary. The flat C API is reached through its function tables
//! ([`ffi`]). Nothing outside this crate sees an OpenVR type.

mod backend;
pub mod ffi;
pub mod locate;

pub use backend::OpenVrBackend;
