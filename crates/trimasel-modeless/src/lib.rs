//! TRIMASEL's no-mode-switch romaji layer (design Section 3.6, Issue #8).
//!
//! This crate sits above the [`trimasel_conversion::ConversionEngine`]
//! boundary and decides, for every token typed on the romaji keyboard,
//! whether it becomes Japanese or stays English, without a global input
//! mode:
//!
//! - [`classify`]: the language decision (signals and segmentation).
//! - [`romaji`]: a clean-room reader of natural romaji.
//! - [`lexicon`]: the compact English lexicon written for TRIMASEL.
//! - [`syntax`]: URL, path, identifier, and number detection.
//! - [`store`]: the local override store (`overrides.json`).
//! - [`composer`]: [`ModelessComposer`], the input controller that drives a
//!   conversion engine.
//! - [`engine`]: [`ModelessEngine`], the same layer behind the
//!   `ConversionEngine` trait, so the keyboard overlay and the local
//!   protocol server use it without depending on this crate's types.
//!
//! The crate is OS-independent and depends only on `trimasel-conversion`.
//! Nothing typed leaves your PC: the store is a local file, and private
//! mode sends nothing to the engine and writes nothing.

pub mod classify;
pub mod composer;
pub mod engine;
mod json;
pub mod lexicon;
pub mod romaji;
pub mod store;
pub mod syntax;

pub use classify::{
    Context, Decision, FieldHint, Language, Preferences, Reason, Run, Stage, TokenLanguage,
    classify,
};
pub use composer::{
    ClearReport, ComposerConfig, ComposerState, ModelessComposer, ViewCandidate, ViewCandidateId,
};
pub use engine::{
    COMPOSITION_CANDIDATE, MIXED_CANDIDATE, ModelessControl, ModelessEngine, RAW_ASCII_CANDIDATE,
};
pub use lexicon::{LexClass, Lexicon};
pub use store::OverrideStore;
