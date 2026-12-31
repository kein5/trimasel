//! TRIMASEL's OS-independent keyboard overlay core (design Sections 3.1 to
//! 3.6 and 3.8).
//!
//! - [`LaserPointer`]: hover, press-lock with hysteresis, key repeat, and
//!   safe suspension for the dashboard and headset standby.
//! - [`PointFilter`]: One Euro Filter smoothing of the laser point.
//! - [`Placement`]: play-space, head-follow, and controller modes, grip
//!   drag, and recenter.
//! - [`KeyboardController`]: keys to `ConversionEngine` calls, draft kept
//!   on close (D6), candidate hover-lock, Generic mode delivery with a
//!   notice for refused text, and ASTAROT mode through the local protocol
//!   server.
//! - [`EmitterSink`]: Generic mode over a platform `TextEmitter`.
//! - [`Menu`] and [`MenuServices`]: the menu and its screens (private
//!   typing, erasing learning, the optional model's consent, licenses, and
//!   erasing saved data).
//! - [`Settings`] and [`SettingsFile`]: `config.json` with atomic writes that
//!   keep a copy of a file that could not be read in full.
//! - [`OverlayApp`]: the per-frame loop over any `VrBackend`.

mod app;
mod controller;
mod delivery;
mod laser;
mod menu;
mod one_euro;
mod phrases;
mod placement;
mod review;
mod settings;

pub use app::{KEYBOARD_KEY, OverlayApp, TickOutcome};
pub use controller::{
    AppCommand, DeliveryError, EngineHost, HOVER_LOCK_MAX, KeyboardController, OutputSink,
    RecordingSink, SinkEvent, SinkMode,
};
pub use delivery::EmitterSink;
pub use laser::{LaserConfig, LaserEvent, LaserPointer};
pub use menu::{
    ConsentText, LicenseText, Menu, MenuRequest, MenuServices, MenuText, ModelStatus, NoServices,
};
pub use one_euro::{OneEuroParams, PointFilter};
pub use placement::{Placement, default_hand_offset, default_head_offset, level_head};
pub use settings::{
    ConversionPreferences, HandSetting, HapticSettings, LaserSettings, PlacementMode,
    PlacementSettings, RepeatSettings, Settings, SettingsError, SettingsFile, UiLanguage,
};
