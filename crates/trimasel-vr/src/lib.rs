//! TRIMASEL's VR runtime boundary (design Section 4.7, D16).
//!
//! [`VrBackend`] abstracts overlay lifecycle, poses, laser intersection,
//! controller input, and haptics so that the keyboard core never sees an
//! OpenVR or OpenXR type. The Windows v1 implementation lives in
//! `trimasel-openvr`; [`MockVrBackend`] is a headless implementation for
//! automated tests. [`OverlayGeometry`] provides software intersection for
//! runtimes without an intersection call (OpenXR) and for the mock.
//!
//! This crate is OS-independent and has no dependencies.

mod backend;
mod geometry;
pub mod math;
mod mock;

pub use backend::{
    ControllerSample, FrameInput, Hand, HapticPulse, Hit, OverlayId, OverlaySpec, Texture,
    VrBackend, VrError, normalize_curvature,
};
pub use geometry::OverlayGeometry;
pub use math::{Pose, Ray, Vec3};
pub use mock::{MockOverlay, MockVrBackend};
