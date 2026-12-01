//! TRIMASEL's OS-independent keyboard overlay core (design Sections 3.1 to
//! 3.6 and 3.8).
//!
//! - [`LaserPointer`]: hover, press-lock with hysteresis, key repeat, and
//!   safe suspension for the dashboard and headset standby.
//! - [`PointFilter`]: One Euro Filter smoothing of the laser point.
//! - [`Placement`]: play-space, head-follow, and controller modes, grip
//!   drag, and recenter.
//! - [`KeyboardController`]: keys to `ConversionEngine` calls, draft kept
//!   on close (D6), and candidate hover-lock.
//! - [`Settings`]: `config.json` with atomic writes.
//! - [`OverlayApp`]: the per-frame loop over any `VrBackend`.

mod app;
mod controller;
mod laser;
mod one_euro;
mod placement;
mod settings;

pub use app::{KEYBOARD_KEY, OverlayApp, TickOutcome};
pub use controller::{
    AppCommand, EngineHost, HOVER_LOCK_MAX, KeyboardController, OutputSink, RecordingSink,
    SinkEvent,
};
pub use laser::{LaserConfig, LaserEvent, LaserPointer};
pub use one_euro::{OneEuroParams, PointFilter};
pub use placement::{Placement, default_hand_offset, default_head_offset, level_head};
pub use settings::{
    HandSetting, HapticSettings, LaserSettings, PlacementMode, PlacementSettings, RepeatSettings,
    Settings, SettingsError, UiLanguage,
};
