//! Small vector and rigid-transform math shared by every VR backend.
//!
//! Conventions (the same in OpenVR and OpenXR): right-handed, meters, `+Y`
//! up, `-Z` forward. A [`Pose`] is a 3x4 row-major matrix whose first three
//! columns are the local X, Y, and Z axes and whose fourth column is the
//! position, matching OpenVR's `HmdMatrix34_t` layout.

use std::ops::{Add, AddAssign, Mul, Neg, Sub};

/// A 3D vector.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub const X: Self = Self::new(1.0, 0.0, 0.0);
    pub const Y: Self = Self::new(0.0, 1.0, 0.0);
    pub const Z: Self = Self::new(0.0, 0.0, 1.0);

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn length(self) -> f32 {
        let x = f64::from(self.x);
        let y = f64::from(self.y);
        let z = f64::from(self.z);
        (x * x + y * y + z * z).sqrt() as f32
    }

    /// Unit vector in the same direction, or `None` for a near-zero vector
    /// or one with non-finite components.
    pub fn normalized(self) -> Option<Self> {
        let len = self.length();
        if len.is_finite() {
            return (len > 1e-6).then(|| self * (1.0 / len));
        }
        if !self.is_finite() {
            return None;
        }
        let scale = self.x.abs().max(self.y.abs()).max(self.z.abs());
        let scaled = Self::new(self.x / scale, self.y / scale, self.z / scale);
        Some(scaled * (1.0 / scaled.length()))
    }

    pub fn lerp(self, o: Self, t: f32) -> Self {
        self + (o - self) * t
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl AddAssign for Vec3 {
    fn add_assign(&mut self, o: Self) {
        *self = *self + o;
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}

impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

/// A rigid transform (rotation and translation), row-major 3x4.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub m: [[f32; 4]; 3],
}

impl Default for Pose {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Pose {
    pub const IDENTITY: Self = Self {
        m: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ],
    };

    /// Builds a pose from its axes (columns) and position.
    pub fn from_axes(x: Vec3, y: Vec3, z: Vec3, position: Vec3) -> Self {
        Self {
            m: [
                [x.x, y.x, z.x, position.x],
                [x.y, y.y, z.y, position.y],
                [x.z, y.z, z.z, position.z],
            ],
        }
    }

    /// A pure translation.
    pub fn translation(p: Vec3) -> Self {
        Self::from_axes(Vec3::X, Vec3::Y, Vec3::Z, p)
    }

    /// Rotation by `angle` radians about the X axis (positive tilts `-Z`
    /// forward upward).
    pub fn rotation_x(angle: f32) -> Self {
        let (s, c) = angle.sin_cos();
        Self::from_axes(
            Vec3::X,
            Vec3::new(0.0, c, s),
            Vec3::new(0.0, -s, c),
            Vec3::ZERO,
        )
    }

    /// Rotation by `angle` radians about the Y axis (positive turns `-Z`
    /// forward to the left, toward `-X`).
    pub fn rotation_y(angle: f32) -> Self {
        let (s, c) = angle.sin_cos();
        Self::from_axes(
            Vec3::new(c, 0.0, -s),
            Vec3::Y,
            Vec3::new(s, 0.0, c),
            Vec3::ZERO,
        )
    }

    /// A pose at `position` whose `-Z` axis points from `position` to
    /// `target`, keeping its X axis horizontal. Returns `None` when the
    /// direction is degenerate or vertical.
    pub fn looking_at(position: Vec3, target: Vec3) -> Option<Self> {
        let forward = (target - position).normalized()?;
        let z = -forward;
        let x = Vec3::Y.cross(z).normalized()?;
        let y = z.cross(x);
        Some(Self::from_axes(x, y, z, position))
    }

    /// A level pose (no pitch or roll) with the given heading and position.
    pub fn from_yaw(yaw: f32, position: Vec3) -> Self {
        let mut p = Self::rotation_y(yaw);
        p.set_position(position);
        p
    }

    pub fn position(&self) -> Vec3 {
        Vec3::new(self.m[0][3], self.m[1][3], self.m[2][3])
    }

    pub fn set_position(&mut self, p: Vec3) {
        self.m[0][3] = p.x;
        self.m[1][3] = p.y;
        self.m[2][3] = p.z;
    }

    pub fn x_axis(&self) -> Vec3 {
        Vec3::new(self.m[0][0], self.m[1][0], self.m[2][0])
    }

    pub fn y_axis(&self) -> Vec3 {
        Vec3::new(self.m[0][1], self.m[1][1], self.m[2][1])
    }

    pub fn z_axis(&self) -> Vec3 {
        Vec3::new(self.m[0][2], self.m[1][2], self.m[2][2])
    }

    /// The direction the pose faces (`-Z`).
    pub fn forward(&self) -> Vec3 {
        -self.z_axis()
    }

    /// Heading in radians: the angle of [`Self::forward`] projected on the
    /// floor, `0` for `-Z`, positive toward `-X` (as [`Self::rotation_y`]).
    /// When the forward projection is nearly zero, use the horizontal
    /// right axis to determine the heading.
    pub fn yaw(&self) -> f32 {
        let f = self.forward();
        if f.x.hypot(f.z) <= 1e-6 {
            let right = self.x_axis();
            return (-right.z).atan2(right.x);
        }
        (-f.x).atan2(-f.z)
    }

    /// Rotates `v` without translating it.
    pub fn transform_vector(&self, v: Vec3) -> Vec3 {
        self.x_axis() * v.x + self.y_axis() * v.y + self.z_axis() * v.z
    }

    pub fn transform_point(&self, p: Vec3) -> Vec3 {
        self.transform_vector(p) + self.position()
    }

    /// `self * local`: applies `local` in this pose's frame.
    pub fn then(&self, local: &Pose) -> Pose {
        Self::from_axes(
            self.transform_vector(local.x_axis()),
            self.transform_vector(local.y_axis()),
            self.transform_vector(local.z_axis()),
            self.transform_point(local.position()),
        )
    }

    /// Inverse of a rigid transform.
    pub fn inverse(&self) -> Pose {
        let (x, y, z) = (self.x_axis(), self.y_axis(), self.z_axis());
        let p = self.position();
        // Transposed rotation; rows become the original axes.
        let r = Self::from_axes(
            Vec3::new(x.x, y.x, z.x),
            Vec3::new(x.y, y.y, z.y),
            Vec3::new(x.z, y.z, z.z),
            Vec3::ZERO,
        );
        let t = -r.transform_vector(p);
        let mut inv = r;
        inv.set_position(t);
        inv
    }

    /// Re-orthonormalizes the rotation (Gram-Schmidt on Z, then X).
    pub fn orthonormalized(&self) -> Pose {
        let z = self.z_axis().normalized().unwrap_or(Vec3::Z);
        let x = self
            .y_axis()
            .cross(z)
            .normalized()
            .or_else(|| z.cross(self.x_axis()).cross(z).normalized())
            .unwrap_or_else(|| {
                let up = if z.y.abs() <= z.x.abs() {
                    Vec3::Y
                } else {
                    Vec3::X
                };
                up.cross(z).normalized().expect("nonparallel axes")
            });
        let y = z.cross(x);
        Self::from_axes(x, y, z, self.position())
    }

    /// Moves `t` (0..1) of the way toward `target`, for smoothing. Rotation
    /// uses normalized linear interpolation of the axes, which is close to
    /// spherical interpolation for the small steps used per frame.
    pub fn approach(&self, target: &Pose, t: f32) -> Pose {
        let t = t.clamp(0.0, 1.0);
        Self::from_axes(
            self.x_axis().lerp(target.x_axis(), t),
            self.y_axis().lerp(target.y_axis(), t),
            self.z_axis().lerp(target.z_axis(), t),
            self.position().lerp(target.position(), t),
        )
        .orthonormalized()
    }

    pub fn is_finite(&self) -> bool {
        self.m.iter().flatten().all(|v| v.is_finite())
    }
}

/// A ray in tracking space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    /// Unit direction.
    pub direction: Vec3,
}

impl Ray {
    /// The `-Z` ray of `pose`.
    pub fn from_pose(pose: &Pose) -> Self {
        Self {
            origin: pose.position(),
            direction: pose.forward().normalized().unwrap_or(-Vec3::Z),
        }
    }

    pub fn at(&self, t: f32) -> Vec3 {
        self.origin + self.direction * t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn length_preserves_large_and_small_representable_magnitudes() {
        for scale in [1e-30_f32, 1e20] {
            let v = Vec3::new(3.0 * scale, 0.0, -4.0 * scale);
            let ratio = v.length() / scale;
            assert!((ratio - 5.0).abs() < 1e-5, "{scale:e}: {ratio}");
        }
    }

    #[test]
    fn normalization_preserves_large_finite_directions() {
        let v = Vec3::new(f32::MAX, 0.0, -f32::MAX);
        let d = std::f32::consts::FRAC_1_SQRT_2;
        assert!(close(v.normalized().unwrap(), Vec3::new(d, 0.0, -d)));
    }

    #[test]
    fn normalization_rejects_invalid_directions() {
        for x in [0.0, 1e-7, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(Vec3::new(x, 0.0, 0.0).normalized(), None, "{x}");
        }
    }

    #[test]
    fn inverse_undoes_pose() {
        let p = Pose::rotation_y(0.7)
            .then(&Pose::rotation_x(-0.3))
            .then(&Pose::translation(Vec3::new(0.2, -0.1, 0.5)));
        let q = p.then(&p.inverse());
        let v = Vec3::new(1.0, 2.0, 3.0);
        assert!(close(q.transform_point(v), v));
    }

    #[test]
    fn yaw_round_trips() {
        use std::f32::consts::FRAC_PI_2;

        for yaw in [-2.5f32, -1.0, 0.0, 0.4, 3.0] {
            let p = Pose::from_yaw(yaw, Vec3::ZERO);
            assert!((p.yaw() - yaw).abs() < 1e-5, "{yaw}");
            for pitch in [-1.0, -FRAC_PI_2, FRAC_PI_2, 1.0] {
                let tilted = p.then(&Pose::rotation_x(pitch));
                assert!((tilted.yaw() - yaw).abs() < 1e-5, "{yaw} at pitch {pitch}");
            }
        }
    }

    #[test]
    fn looking_at_points_forward() {
        let from = Vec3::new(0.0, 1.0, 0.0);
        let to = Vec3::new(1.0, 1.0, -1.0);
        let p = Pose::looking_at(from, to).unwrap();
        assert!(close(p.forward(), (to - from).normalized().unwrap()));
        assert!(p.x_axis().y.abs() < 1e-6, "x axis stays level");
    }

    #[test]
    fn halfway_through_a_half_turn_still_has_a_rigid_inverse() {
        let position = Vec3::new(0.2, 1.0, -0.4);
        for (start, target) in [
            (
                Pose::IDENTITY,
                Pose::from_axes(Vec3::Z, -Vec3::Y, Vec3::X, position),
            ),
            (
                Pose::IDENTITY,
                Pose::from_axes(-Vec3::X, Vec3::Z, Vec3::Y, position),
            ),
            (
                Pose::from_axes(Vec3::X, -Vec3::Z, Vec3::Y, Vec3::ZERO),
                Pose::from_axes(-Vec3::X, Vec3::Z, Vec3::Y, position),
            ),
        ] {
            let mid = start.approach(&target, 0.5);
            assert!(close(mid.position(), position * 0.5));
            assert!(close(mid.x_axis().cross(mid.y_axis()), mid.z_axis()));
            for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                assert!(close(
                    mid.inverse().transform_point(mid.transform_point(axis)),
                    axis
                ));
            }
        }
    }

    #[test]
    fn approach_reaches_target() {
        let a = Pose::IDENTITY;
        let b = Pose::from_yaw(1.0, Vec3::new(1.0, 0.0, 0.0));
        let c = a.approach(&b, 1.0);
        assert!(close(c.position(), b.position()));
        assert!(close(c.forward(), b.forward()));
    }
}
