//! TRIMASEL's conversion boundary (design Section 4.4).
//!
//! This crate is OS-independent and has no dependencies. It defines the
//! [`ConversionEngine`] trait, the engine-neutral data types, the optional
//! [`ZenzExtension`] capability, the [`AsciiFallbackEngine`], and the
//! [`ResilientEngine`] wrapper that restarts a failed backend with backoff
//! and falls back to direct ASCII input meanwhile.

mod ascii;
mod engine;
mod resilient;
mod types;

pub use ascii::AsciiFallbackEngine;
pub use engine::{ConversionEngine, ZenzExtension, ZenzSettings};
pub use resilient::{Clock, ResilientEngine, RestartPolicy, SystemClock};
pub use types::{
    AsyncDelay, Candidate, CandidateId, CandidateList, ConversionState, EngineAction,
    EngineCapabilities, EngineError, EngineFlavor, EngineHealth, EngineResult, Key, KeyStroke,
    Modifiers, Preedit, PreeditSegment, SegmentDirection, SegmentStyle, SessionHandle,
};
