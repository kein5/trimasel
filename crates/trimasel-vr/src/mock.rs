//! A headless `VrBackend` for automated tests.
//!
//! Tests script the headset and controller state frame by frame and read
//! back what the overlay core did: overlay poses, visibility, uploaded
//! textures, and haptic pulses. Intersections use [`OverlayGeometry`].

use std::collections::BTreeMap;
use std::time::Duration;

use crate::backend::{
    ControllerSample, FrameInput, Hand, HapticPulse, Hit, OverlayId, OverlaySpec, Texture,
    VrBackend, VrError, normalize_curvature,
};
use crate::geometry::OverlayGeometry;
use crate::math::{Pose, Ray, Vec3};

/// Recorded state of one mock overlay.
#[derive(Clone, Debug, PartialEq)]
pub struct MockOverlay {
    pub spec: OverlaySpec,
    pub width_m: f32,
    pub curvature: f32,
    pub pose: Option<Pose>,
    pub visible: bool,
    /// Size of the last uploaded texture.
    pub texture_size: Option<(u32, u32)>,
    /// Last uploaded pixels.
    pub texture: Vec<u8>,
    /// Number of texture uploads.
    pub uploads: u32,
}

impl MockOverlay {
    pub fn geometry(&self) -> Option<OverlayGeometry> {
        let (w, h) = self.texture_size?;
        Some(OverlayGeometry {
            pose: self.pose?,
            width_m: self.width_m,
            aspect: h as f32 / w as f32,
            curvature: self.curvature,
        })
    }
}

/// Headless backend driven by tests.
#[derive(Debug, Default)]
pub struct MockVrBackend {
    /// What the next [`VrBackend::poll`] returns.
    pub frame: FrameInput,
    pub overlays: BTreeMap<u64, MockOverlay>,
    pub haptics: Vec<(Hand, HapticPulse)>,
    pub polls: u64,
    next_id: u64,
}

impl MockVrBackend {
    /// A backend with the headset at standing eye height, active, and both
    /// controllers connected, held low in front of the user.
    pub fn new() -> Self {
        let mut b = Self::default();
        b.frame.hmd = Some(Pose::translation(Vec3::new(0.0, 1.6, 0.0)));
        b.frame.headset_active = true;
        for hand in Hand::ALL {
            let x = if hand == Hand::Left { -0.2 } else { 0.2 };
            b.frame.controllers[hand.index()] = ControllerSample {
                connected: true,
                aim: Some(Pose::translation(Vec3::new(x, 1.1, -0.25))),
                trigger: 0.0,
                grip: false,
            };
        }
        b
    }

    pub fn overlay(&self, id: OverlayId) -> &MockOverlay {
        &self.overlays[&id.0]
    }

    /// Finds an overlay by its key.
    pub fn overlay_by_key(&self, key: &str) -> Option<(OverlayId, &MockOverlay)> {
        self.overlays
            .iter()
            .find(|(_, o)| o.spec.key == key)
            .map(|(id, o)| (OverlayId(*id), o))
    }

    pub fn controller_mut(&mut self, hand: Hand) -> &mut ControllerSample {
        &mut self.frame.controllers[hand.index()]
    }

    /// Points `hand`'s controller at `uv` on overlay `id` from its current
    /// position. Returns `false` when the overlay has no geometry yet.
    pub fn aim_at(&mut self, hand: Hand, id: OverlayId, uv: [f32; 2]) -> bool {
        let Some(g) = self.overlays.get(&id.0).and_then(MockOverlay::geometry) else {
            return false;
        };
        let from = self.frame.controllers[hand.index()]
            .aim
            .map(|p| p.position())
            .unwrap_or(Vec3::new(0.0, 1.1, -0.25));
        let (target, _) = g.point_at_uv(uv);
        match Pose::looking_at(from, target) {
            Some(pose) => {
                self.frame.controllers[hand.index()].aim = Some(pose);
                true
            }
            None => false,
        }
    }

    /// Points `hand`'s controller away from every overlay.
    pub fn aim_away(&mut self, hand: Hand) {
        let from = self.frame.controllers[hand.index()]
            .aim
            .map(|p| p.position())
            .unwrap_or(Vec3::new(0.0, 1.1, -0.25));
        self.frame.controllers[hand.index()].aim =
            Pose::looking_at(from, from + Vec3::new(0.0, -1.0, 0.2));
    }

    pub fn set_trigger(&mut self, hand: Hand, value: f32) {
        self.frame.controllers[hand.index()].trigger = value;
    }

    pub fn set_grip(&mut self, hand: Hand, pressed: bool) {
        self.frame.controllers[hand.index()].grip = pressed;
    }

    fn get(&mut self, id: OverlayId) -> Result<&mut MockOverlay, VrError> {
        self.overlays
            .get_mut(&id.0)
            .ok_or_else(|| VrError::Overlay(format!("unknown overlay {}", id.0)))
    }
}

impl VrBackend for MockVrBackend {
    fn runtime_name(&self) -> &str {
        "Mock"
    }

    fn create_overlay(&mut self, spec: &OverlaySpec) -> Result<OverlayId, VrError> {
        if spec.key.contains('\0') {
            return Err(VrError::Overlay("overlay key contains NUL".into()));
        }
        if spec.name.contains('\0') {
            return Err(VrError::Overlay("overlay name contains NUL".into()));
        }
        if self.overlays.values().any(|o| o.spec.key == spec.key) {
            return Err(VrError::Overlay(format!("duplicate key {}", spec.key)));
        }
        OverlaySpec::validate_width(spec.width_m)?;
        self.next_id += 1;
        self.overlays.insert(
            self.next_id,
            MockOverlay {
                spec: spec.clone(),
                width_m: spec.width_m,
                curvature: 0.0,
                pose: None,
                visible: false,
                texture_size: None,
                texture: Vec::new(),
                uploads: 0,
            },
        );
        Ok(OverlayId(self.next_id))
    }

    fn destroy_overlay(&mut self, id: OverlayId) {
        self.overlays.remove(&id.0);
    }

    fn set_texture(&mut self, id: OverlayId, texture: &Texture<'_>) -> Result<(), VrError> {
        texture.validate()?;
        let o = self.get(id)?;
        o.texture_size = Some((texture.width, texture.height));
        o.texture.clear();
        o.texture.extend_from_slice(texture.rgba);
        o.uploads += 1;
        Ok(())
    }

    fn set_width(&mut self, id: OverlayId, width_m: f32) -> Result<(), VrError> {
        let overlay = self.get(id)?;
        OverlaySpec::validate_width(width_m)?;
        overlay.width_m = width_m;
        Ok(())
    }

    fn set_curvature(&mut self, id: OverlayId, curvature: f32) -> Result<(), VrError> {
        let overlay = self.get(id)?;
        overlay.curvature = normalize_curvature(curvature)?;
        Ok(())
    }

    fn set_transform(&mut self, id: OverlayId, pose: &Pose) -> Result<(), VrError> {
        let overlay = self.get(id)?;
        if !pose.is_finite() {
            return Err(VrError::Overlay("overlay pose must be finite".into()));
        }
        overlay.pose = Some(*pose);
        Ok(())
    }

    fn set_visible(&mut self, id: OverlayId, visible: bool) -> Result<(), VrError> {
        self.get(id)?.visible = visible;
        Ok(())
    }

    fn poll(&mut self) -> Result<FrameInput, VrError> {
        self.polls += 1;
        Ok(self.frame)
    }

    fn intersect(&mut self, id: OverlayId, ray: &Ray) -> Option<Hit> {
        // Like OpenVR: no intersections while the headset is in standby.
        if !self.frame.headset_active {
            return None;
        }
        let o = self.overlays.get(&id.0)?;
        if !o.visible {
            return None;
        }
        o.geometry()?.intersect(ray)
    }

    fn haptic(&mut self, hand: Hand, pulse: HapticPulse) {
        self.haptics.push((hand, pulse));
    }

    fn wait_frame(&mut self, _timeout: Duration) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aims_and_intersects() {
        let mut b = MockVrBackend::new();
        let id = b
            .create_overlay(&OverlaySpec {
                key: "k".into(),
                name: "n".into(),
                width_m: 0.6,
                sort_order: 0,
            })
            .unwrap();
        assert!(!b.aim_at(Hand::Right, id, [0.25, 0.75]));
        let px = vec![0u8; 8 * 4 * 4];
        b.set_texture(
            id,
            &Texture {
                width: 8,
                height: 4,
                rgba: &px,
            },
        )
        .unwrap();
        b.set_transform(id, &Pose::translation(Vec3::new(0.0, 1.2, -0.7)))
            .unwrap();
        assert!(b.aim_at(Hand::Right, id, [0.25, 0.75]));
        let frame = b.poll().unwrap();
        let ray = Ray::from_pose(&frame.controller(Hand::Right).aim.unwrap());
        assert!(b.intersect(id, &ray).is_none());
        b.set_visible(id, true).unwrap();
        let hit = b.intersect(id, &ray).unwrap();
        assert!((hit.uv[0] - 0.25).abs() < 1e-3 && (hit.uv[1] - 0.75).abs() < 1e-3);
        b.frame.headset_active = false;
        assert!(b.intersect(id, &ray).is_none());
    }

    fn spec() -> OverlaySpec {
        OverlaySpec {
            key: "test".into(),
            name: "Test".into(),
            width_m: 1.0,
            sort_order: 0,
        }
    }

    #[test]
    fn nonfinite_transform_preserves_the_previous_pose() {
        let mut vr = MockVrBackend::new();
        let id = vr.create_overlay(&spec()).unwrap();
        let pose = Pose::translation(Vec3::new(0.0, 1.2, -0.7));
        vr.set_transform(id, &pose).unwrap();

        for (row, col, value) in [
            (0, 1, f32::NAN),
            (1, 3, f32::INFINITY),
            (2, 3, f32::NEG_INFINITY),
        ] {
            let mut invalid = pose;
            invalid.m[row][col] = value;
            assert!(matches!(
                vr.set_transform(id, &invalid),
                Err(VrError::Overlay(_))
            ));
            assert_eq!(vr.overlay(id).pose, Some(pose));
        }
    }

    #[test]
    fn overlay_creation_rejects_nul_in_key_or_name() {
        let mut vr = MockVrBackend::new();
        for (key, name) in [("test\0key", "Test"), ("test", "Test\0name")] {
            let invalid = OverlaySpec {
                key: key.into(),
                name: name.into(),
                ..spec()
            };
            assert!(matches!(
                vr.create_overlay(&invalid),
                Err(VrError::Overlay(_))
            ));
            assert!(vr.overlay_by_key(key).is_none());
        }
        assert!(vr.create_overlay(&spec()).is_ok());
    }

    #[test]
    fn invalid_width_does_not_reserve_an_overlay_key() {
        let mut vr = MockVrBackend::new();
        for width_m in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let invalid = OverlaySpec { width_m, ..spec() };
            assert!(matches!(
                vr.create_overlay(&invalid),
                Err(VrError::Overlay(_))
            ));
            assert!(vr.overlay_by_key(&invalid.key).is_none());
        }
        assert!(vr.create_overlay(&spec()).is_ok());
    }

    #[test]
    fn invalid_width_preserves_the_last_valid_size() {
        let mut vr = MockVrBackend::new();
        let id = vr.create_overlay(&spec()).unwrap();
        vr.set_width(id, 0.75).unwrap();
        for width_m in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(matches!(
                vr.set_width(id, width_m),
                Err(VrError::Overlay(_))
            ));
            assert_eq!(vr.overlay(id).width_m, 0.75);
        }
    }

    #[test]
    fn reused_key_never_revives_a_destroyed_handle() {
        let mut vr = MockVrBackend::new();
        let old = vr.create_overlay(&spec()).unwrap();
        assert!(vr.create_overlay(&spec()).is_err());
        vr.destroy_overlay(old);
        let new = vr.create_overlay(&spec()).unwrap();
        assert_ne!(old, new);
        assert!(vr.set_visible(old, true).is_err());
        assert!(!vr.overlay(new).visible);
    }

    #[test]
    fn curvature_clamps_to_the_openvr_range() {
        let mut vr = MockVrBackend::new();
        let id = vr.create_overlay(&spec()).unwrap();
        for (value, expected) in [(-0.5, 0.0), (0.25, 0.25), (1.5, 1.0)] {
            vr.set_curvature(id, value).unwrap();
            assert_eq!(vr.overlay(id).curvature, expected);
        }
    }

    #[test]
    fn nonfinite_curvature_preserves_the_previous_setting() {
        let mut vr = MockVrBackend::new();
        let id = vr.create_overlay(&spec()).unwrap();
        vr.set_curvature(id, 0.25).unwrap();
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(matches!(
                vr.set_curvature(id, value),
                Err(VrError::Overlay(_))
            ));
            assert_eq!(vr.overlay(id).curvature, 0.25);
        }
    }

    #[test]
    fn rejected_texture_leaves_the_previous_upload_intact() {
        let mut vr = MockVrBackend::new();
        let id = vr.create_overlay(&spec()).unwrap();
        let image = Texture {
            width: 2,
            height: 1,
            rgba: &[10; 8],
        };
        vr.set_texture(id, &image).unwrap();
        let before = vr.overlay(id).clone();
        for (width, height) in [(1 << 31, 1 << 31), (0, 1), (1, 0)] {
            let invalid = Texture {
                width,
                height,
                rgba: &[],
            };
            assert!(matches!(
                vr.set_texture(id, &invalid),
                Err(VrError::Overlay(_))
            ));
            assert_eq!(vr.overlay(id), &before);
        }
        for rgba in [&[1; 7][..], &[1; 9][..]] {
            assert!(vr.set_texture(id, &Texture { rgba, ..image }).is_err());
            assert_eq!(vr.overlay(id), &before);
        }
    }
}
