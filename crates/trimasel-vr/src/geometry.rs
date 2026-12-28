//! Software overlay geometry: ray intersection and UV-to-point mapping for
//! flat and horizontally curved overlays.
//!
//! The mock backend uses it in tests, and an OpenXR backend uses it in place
//! of OpenVR's `ComputeOverlayIntersection`.

use crate::backend::Hit;
use crate::math::{Pose, Ray, Vec3};

/// Shape and placement of one overlay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayGeometry {
    pub pose: Pose,
    pub width_m: f32,
    /// Height divided by width (texture height / texture width).
    pub aspect: f32,
    /// Fraction of a full cylinder, `0.0` for flat (see
    /// [`crate::VrBackend::set_curvature`]).
    pub curvature: f32,
}

const MIN_CURVATURE: f32 = 1e-4;
const UV_EDGE_TOLERANCE: f32 = 1e-6;

impl OverlayGeometry {
    pub fn height_m(&self) -> f32 {
        self.width_m * self.aspect
    }

    /// Cylinder radius, or `None` for a flat overlay.
    pub fn radius(&self) -> Option<f32> {
        (self.curvature > MIN_CURVATURE)
            .then(|| self.width_m / (2.0 * std::f32::consts::PI * self.curvature.min(1.0)))
    }

    /// Point on the surface and its normal (toward the viewer) for `uv`.
    pub fn point_at_uv(&self, uv: [f32; 2]) -> (Vec3, Vec3) {
        let y = (0.5 - uv[1]) * self.height_m();
        let s = (uv[0] - 0.5) * self.width_m;
        let (local, normal) = match self.radius() {
            None => (Vec3::new(s, y, 0.0), Vec3::Z),
            Some(r) => {
                let theta = s / r;
                let (sin, cos) = theta.sin_cos();
                // Center of the cylinder is at (0, y, r); the surface at
                // theta = 0 is the overlay origin.
                let z = 2.0 * r * (0.5 * theta).sin().powi(2);
                let p = Vec3::new(r * sin, y, z);
                let n = Vec3::new(-sin, 0.0, cos);
                (p, n)
            }
        };
        (
            self.pose.transform_point(local),
            self.pose.transform_vector(normal),
        )
    }

    /// Intersects `ray` with the front side of the surface.
    pub fn intersect(&self, ray: &Ray) -> Option<Hit> {
        let height = self.height_m();
        if !self.width_m.is_finite()
            || self.width_m <= 0.0
            || !height.is_finite()
            || height <= 0.0
            || !self.curvature.is_finite()
        {
            return None;
        }
        let inv = self.pose.inverse();
        let o = inv.transform_point(ray.origin);
        let d = inv.transform_vector(ray.direction);
        let hit = match self.radius() {
            None => {
                // Front side only: the ray must travel toward -Z.
                if d.z >= -1e-6 {
                    return None;
                }
                let t = -o.z / d.z;
                if t <= 0.0 {
                    return None;
                }
                let p = o + d * t;
                let u = p.x / self.width_m + 0.5;
                (t, u, p.y, Vec3::Z)
            }
            Some(r) => {
                // (x)^2 + (z - r)^2 = r^2 with the ray o + t d.
                let [ox, oz, dx, dz, radius] = [o.x, o.z, d.x, d.z, r].map(f64::from);
                let a = dx * dx + dz * dz;
                if a < 1e-9 {
                    return None;
                }
                let b = 2.0 * (ox * dx + (oz - radius) * dz);
                let c = ox * ox + oz * (oz - 2.0 * radius);
                let disc = b * b - 4.0 * a * c;
                if disc < 0.0 {
                    return None;
                }
                let sq = disc.sqrt();
                let mut best = None;
                for t in [(-b - sq) / (2.0 * a), (-b + sq) / (2.0 * a)] {
                    let t = t as f32;
                    if t <= 0.0 {
                        continue;
                    }
                    let p = o + d * t;
                    let theta = p.x.atan2(r - p.z);
                    let n = Vec3::new(-theta.sin(), 0.0, theta.cos());
                    // The viewer side faces the cylinder axis.
                    if d.dot(n) >= 0.0 {
                        continue;
                    }
                    best = Some((t, theta * r / self.width_m + 0.5, p.y, n));
                    break;
                }
                best?
            }
        };
        let (t, u, y, n) = hit;
        let v = 0.5 - y / height;
        let bounds = -UV_EDGE_TOLERANCE..=1.0 + UV_EDGE_TOLERANCE;
        if !bounds.contains(&u) || !bounds.contains(&v) {
            return None;
        }
        Some(Hit {
            uv: [u.clamp(0.0, 1.0), v.clamp(0.0, 1.0)],
            point: ray.at(t),
            normal: self.pose.transform_vector(n),
            distance: t,
        })
    }

    /// A ray from `from` toward the surface point at `uv`, for tests and
    /// scripted input.
    pub fn ray_to_uv(&self, from: Vec3, uv: [f32; 2]) -> Option<Ray> {
        let (p, _) = self.point_at_uv(uv);
        Some(Ray {
            origin: from,
            direction: (p - from).normalized()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry(curvature: f32) -> OverlayGeometry {
        OverlayGeometry {
            pose: Pose::from_yaw(0.3, Vec3::new(0.1, 1.2, -0.7)),
            width_m: 0.62,
            aspect: 0.5,
            curvature,
        }
    }

    #[test]
    fn invalid_dimensions_cannot_receive_center_hits() {
        for curvature in [0.0, 0.15] {
            let g = geometry(curvature);
            let eye = g.pose.transform_point(Vec3::new(0.0, 0.0, 0.6));
            let ray = g.ray_to_uv(eye, [0.5, 0.5]).unwrap();
            assert!(g.intersect(&ray).is_some());

            for curvature in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                let invalid = OverlayGeometry { curvature, ..g };
                assert!(invalid.intersect(&ray).is_none(), "{invalid:?}");
            }

            for (width_m, aspect) in [
                (-1.0, 0.5),
                (f32::INFINITY, 0.5),
                (1.0, -0.5),
                (1.0, f32::INFINITY),
                (2.0, f32::MAX),
            ] {
                let invalid = OverlayGeometry {
                    width_m,
                    aspect,
                    ..g
                };
                assert!(invalid.intersect(&ray).is_none(), "{invalid:?}");
            }
        }
    }

    #[test]
    fn uv_round_trips_flat_and_curved() {
        for curvature in [0.0, 0.00011, 0.001, 0.005, 0.1, 0.25] {
            let g = geometry(curvature);
            let eye = g.pose.transform_point(Vec3::new(0.0, 0.1, 0.6));
            for uv in [[0.5, 0.5], [0.05, 0.1], [0.93, 0.88], [0.3, 0.7]] {
                let ray = g.ray_to_uv(eye, uv).unwrap();
                let hit = g.intersect(&ray).expect("hit");
                assert!(
                    (hit.uv[0] - uv[0]).abs() < 1e-3,
                    "{curvature} {uv:?} {hit:?}"
                );
                assert!(
                    (hit.uv[1] - uv[1]).abs() < 1e-3,
                    "{curvature} {uv:?} {hit:?}"
                );
                assert!(hit.normal.dot(ray.direction) < 0.0);
            }
        }
    }

    #[test]
    fn rays_at_the_boundary_hit_but_rays_beyond_it_miss() {
        for curvature in [0.0, 0.00011, 0.001, 0.005, 0.1, 0.25] {
            let g = geometry(curvature);
            let eye = g.pose.transform_point(Vec3::new(0.0, 0.1, 0.6));
            for uv in [[0.0, 0.5], [1.0, 0.5], [0.5, 0.0], [0.5, 1.0]] {
                let ray = g.ray_to_uv(eye, uv).unwrap();
                let hit = g
                    .intersect(&ray)
                    .unwrap_or_else(|| panic!("{curvature} {uv:?}"));
                for (actual, expected) in hit.uv.into_iter().zip(uv) {
                    assert!((0.0..=1.0).contains(&actual));
                    assert!((actual - expected).abs() < 1e-5);
                }
            }
            for uv in [[-0.001, 0.5], [1.001, 0.5], [0.5, -0.001], [0.5, 1.001]] {
                let ray = g.ray_to_uv(eye, uv).unwrap();
                assert!(g.intersect(&ray).is_none(), "{curvature} {uv:?}");
            }
        }
    }

    #[test]
    fn misses_outside_and_from_behind() {
        let g = geometry(0.0);
        let eye = g.pose.transform_point(Vec3::new(0.0, 0.0, 0.6));
        let away = Ray {
            origin: eye,
            direction: g.pose.z_axis(),
        };
        assert!(g.intersect(&away).is_none());
        let behind = g.pose.transform_point(Vec3::new(0.0, 0.0, -0.6));
        let back_ray = Ray {
            origin: behind,
            direction: g.pose.z_axis(),
        };
        assert!(g.intersect(&back_ray).is_none());
        let wide = Ray {
            origin: eye,
            direction: (g.pose.transform_point(Vec3::new(0.5, 0.0, 0.0)) - eye)
                .normalized()
                .unwrap(),
        };
        assert!(g.intersect(&wide).is_none());
    }

    #[test]
    fn curved_edges_bend_toward_viewer() {
        let g = geometry(0.15);
        let (center, _) = g.point_at_uv([0.5, 0.5]);
        let (edge, n) = g.point_at_uv([0.0, 0.5]);
        let local = g.pose.inverse().transform_point(edge);
        assert!(local.z > 0.0, "edge comes forward: {local:?}");
        assert!((center - g.pose.position()).length() < 1e-5);
        assert!(g.pose.inverse().transform_vector(n).x > 0.0);
    }
}
