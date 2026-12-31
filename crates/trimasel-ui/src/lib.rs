//! TRIMASEL's keyboard canvas (design Sections 3.4, 3.5, 4.2; D4, D5, D8,
//! D15).
//!
//! - [`Layout`]: key geometry, the permanent number row, and hit-testing.
//! - [`KeyboardView`]: what to show (composition, candidates, hover and
//!   press state, and an optional [`PanelView`] for the menu, questions,
//!   notices, and long texts), independent of the conversion engine and VR
//!   runtime.
//! - [`build_scene`]: a font-independent display list with a deterministic
//!   text snapshot.
//! - [`Renderer`]: a thin rasterizer over `tiny-skia` and `cosmic-text`
//!   producing straight-alpha RGBA for the overlay.
//! - [`FontProvider`]: runtime system-font sourcing (no fonts bundled).
//!
//! Nothing here depends on Windows APIs, OpenVR, or the conversion engine.

pub mod fonts;
mod geom;
pub mod kana;
pub mod layout;
pub mod png;
mod render;
pub mod samples;
mod scene;
mod theme;
mod view;

pub use fonts::{FileFonts, FontFile, FontProvider, NoFonts, WindowsSystemFonts, system_fonts};
pub use geom::{Color, Point, Rect};
pub use layout::{HitContext, KeyKind, KeySlot, Layer, Layout, Target};
pub use render::{Renderer, RgbaImage, beam_image, pointer_image, to_straight_rgba};
pub use scene::{Align, Item, Scene, Span, TextStyle, Underline, build_scene};
pub use theme::{Strings, Theme};
pub use view::{
    ButtonLook, CandidateView, DeliveryMode, EngineStatus, KeyboardView, PanelButton, PanelText,
    PanelView, PlacementView, PreviewView, Reticle, SegmentLook, SegmentView, ShiftState, WordSide,
    wrap_text,
};
