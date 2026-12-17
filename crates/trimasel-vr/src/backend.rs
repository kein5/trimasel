//! The `VrBackend` trait (design Section 4.7, D16) and its data types.
//!
//! The contract is written so that both an OpenVR overlay application
//! (Windows v1) and an OpenXR runtime with an overlay extension
//! (`XR_EXTX_overlay`, for example Monado or WiVRn on Linux) can implement
//! it. No OpenVR or OpenXR type appears here.

use std::fmt;
use std::time::Duration;

use crate::math::{Pose, Ray, Vec3};

/// One of the two hands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hand {
    Left,
    Right,
}

impl Hand {
    pub const ALL: [Hand; 2] = [Hand::Left, Hand::Right];

    /// `0` for left, `1` for right.
    pub const fn index(self) -> usize {
        match self {
            Hand::Left => 0,
            Hand::Right => 1,
        }
    }

    pub const fn other(self) -> Hand {
        match self {
            Hand::Left => Hand::Right,
            Hand::Right => Hand::Left,
        }
    }
}

/// Identifier of an overlay created by a backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OverlayId(pub u64);

/// What to create.
#[derive(Clone, Debug, PartialEq)]
pub struct OverlaySpec {
    /// Unique, stable key (for example `trimasel.keyboard`).
    pub key: String,
    /// Human-readable name.
    pub name: String,
    /// Finite, positive width in meters. The height follows the texture
    /// aspect ratio (square texels).
    pub width_m: f32,
    /// Draw order among TRIMASEL's overlays; higher draws on top.
    pub sort_order: u32,
}

impl OverlaySpec {
    /// Check the physical width before creating or resizing an overlay.
    pub fn validate_width(width_m: f32) -> Result<(), VrError> {
        if !width_m.is_finite() || width_m <= 0.0 {
            return Err(VrError::Overlay(
                "overlay width must be finite and positive".into(),
            ));
        }
        Ok(())
    }
}

/// An image to show on an overlay: 8-bit RGBA with straight
/// (non-premultiplied) alpha, rows from top to bottom.
#[derive(Clone, Copy, Debug)]
pub struct Texture<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
}

impl Texture<'_> {
    /// Checks that both dimensions are nonzero and the RGBA buffer fits them exactly.
    pub fn validate(&self) -> Result<(), VrError> {
        if self.width == 0 || self.height == 0 {
            return Err(VrError::Overlay(
                "texture dimensions must be nonzero".into(),
            ));
        }
        let expected = (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| VrError::Overlay("texture byte count overflow".into()))?;
        if self.rgba.len() != expected {
            return Err(VrError::Overlay(format!(
                "texture has {} bytes, expected {expected}",
                self.rgba.len()
            )));
        }
        Ok(())
    }
}

/// State of one tracked controller in one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ControllerSample {
    pub connected: bool,
    /// Aim pose in tracking space; the laser points along its `-Z` axis.
    /// `None` while tracking is lost.
    pub aim: Option<Pose>,
    /// Trigger pull, `0.0` (released) to `1.0` (fully pulled).
    pub trigger: f32,
    /// Grip (squeeze) button state.
    pub grip: bool,
}

/// Everything the overlay core reads from the runtime in one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameInput {
    /// Headset pose in tracking space, when tracked.
    pub hmd: Option<Pose>,
    /// `false` while the headset is in standby or set aside. Runtimes
    /// report no overlay intersections in that state (design Section 3.3).
    pub headset_active: bool,
    /// `true` while the runtime's own dashboard or system menu is open. The
    /// runtime then withholds controller buttons from applications.
    pub dashboard_visible: bool,
    /// Indexed by [`Hand::index`].
    pub controllers: [ControllerSample; 2],
    /// The runtime asked applications to exit.
    pub quit_requested: bool,
}

impl FrameInput {
    pub fn controller(&self, hand: Hand) -> &ControllerSample {
        &self.controllers[hand.index()]
    }
}

/// Where a ray meets an overlay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// Texture coordinates, `(0, 0)` at the top-left of the image as the
    /// user sees it and `(1, 1)` at the bottom-right.
    pub uv: [f32; 2],
    /// Hit point in tracking space.
    pub point: Vec3,
    /// Surface normal at the hit point, facing the viewer.
    pub normal: Vec3,
    /// Distance from the ray origin in meters.
    pub distance: f32,
}

/// A haptic pulse request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HapticPulse {
    pub duration: Duration,
    /// Strength, `0.0` to `1.0`. Backends without amplitude control use
    /// only the duration.
    pub amplitude: f32,
}

/// Errors reported by a backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VrError {
    /// The VR runtime is not installed or its loader library is missing.
    RuntimeUnavailable(String),
    /// The runtime refused to start the application.
    Init(String),
    /// An overlay operation failed.
    Overlay(String),
    /// The runtime connection was lost.
    Lost(String),
}

impl fmt::Display for VrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RuntimeUnavailable(m) => write!(f, "VR runtime unavailable: {m}"),
            Self::Init(m) => write!(f, "VR runtime initialization failed: {m}"),
            Self::Overlay(m) => write!(f, "VR overlay error: {m}"),
            Self::Lost(m) => write!(f, "VR runtime connection lost: {m}"),
        }
    }
}

impl std::error::Error for VrError {}

/// Clamps finite curvature to `[0.0, 1.0]` and rejects NaN and infinities.
pub fn normalize_curvature(curvature: f32) -> Result<f32, VrError> {
    if !curvature.is_finite() {
        return Err(VrError::Overlay("curvature must be finite".into()));
    }
    Ok(curvature.clamp(0.0, 1.0))
}

/// TRIMASEL's VR runtime boundary (D16).
///
/// Coordinates are in the runtime's standing tracking space (see
/// [`crate::math`]). An overlay is a quad in its local XY plane, centered on
/// its pose and seen from its `+Z` side. Curvature bends it around a
/// vertical axis on the viewer's side.
///
/// Mapping notes for implementers:
/// - OpenVR: overlays are `IVROverlay` handles; `intersect` uses
///   `ComputeOverlayIntersection`; textures go through `SetOverlayRaw`.
/// - OpenXR (`XR_EXTX_overlay`): overlays become quad or cylinder
///   composition layers submitted every frame from swapchains;
///   `intersect` uses [`crate::OverlayGeometry`] because OpenXR has no
///   intersection call.
pub trait VrBackend {
    /// Short runtime name for status display and logs, such as `OpenVR`.
    fn runtime_name(&self) -> &str;

    /// Creates a hidden overlay.
    fn create_overlay(&mut self, spec: &OverlaySpec) -> Result<OverlayId, VrError>;

    /// Destroys an overlay. Unknown ids are ignored.
    fn destroy_overlay(&mut self, id: OverlayId);

    /// Replaces the overlay image.
    fn set_texture(&mut self, id: OverlayId, texture: &Texture<'_>) -> Result<(), VrError>;

    /// Set a finite, positive width in meters.
    fn set_width(&mut self, id: OverlayId, width_m: f32) -> Result<(), VrError>;

    /// Horizontal curvature as a fraction of a full cylinder: `0.0` is flat,
    /// `1.0` closes the overlay into a cylinder. The radius is
    /// `width / (2 * PI * curvature)`.
    /// Backends clamp finite values to `[0.0, 1.0]` and return
    /// [`VrError::Overlay`] for NaN or infinity without changing the overlay.
    fn set_curvature(&mut self, id: OverlayId, curvature: f32) -> Result<(), VrError>;

    /// Sets the absolute pose in tracking space. A non-finite pose returns
    /// [`VrError::Overlay`] and leaves the previous transform unchanged.
    fn set_transform(&mut self, id: OverlayId, pose: &Pose) -> Result<(), VrError>;

    fn set_visible(&mut self, id: OverlayId, visible: bool) -> Result<(), VrError>;

    /// Reads poses, controller state, and runtime events for this frame.
    fn poll(&mut self) -> Result<FrameInput, VrError>;

    /// Intersects `ray` with a visible overlay.
    fn intersect(&mut self, id: OverlayId, ray: &Ray) -> Option<Hit>;

    /// Plays a haptic pulse on one controller.
    fn haptic(&mut self, hand: Hand, pulse: HapticPulse);

    /// Waits until the runtime is ready for the next frame, or `timeout`.
    fn wait_frame(&mut self, timeout: Duration);
}
