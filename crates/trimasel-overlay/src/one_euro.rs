//! One Euro Filter for the laser point (Casiez, Roussel, and Vogel, CHI
//! 2012), implemented from the published algorithm.
//!
//! Slow movements (hand tremor while aiming) are smoothed strongly; fast
//! movements pass with little lag because the cutoff rises with speed.

use std::time::Instant;

use trimasel_ui::Point;

/// Parameters in canvas pixels and seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OneEuroParams {
    /// Cutoff frequency at rest, in hertz.
    pub min_cutoff: f32,
    /// How fast the cutoff rises with speed (per pixel per second).
    pub beta: f32,
    /// Cutoff for the speed estimate, in hertz.
    pub d_cutoff: f32,
}

fn alpha(cutoff: f32, dt: f32) -> f32 {
    let tau = 1.0 / (2.0 * std::f32::consts::PI * cutoff.max(1e-3));
    1.0 / (1.0 + tau / dt)
}

#[derive(Clone, Copy, Debug, Default)]
struct Axis {
    value: f32,
    speed: f32,
}

/// Two-axis One Euro Filter.
#[derive(Clone, Debug)]
pub struct PointFilter {
    params: OneEuroParams,
    state: Option<(Instant, Axis, Axis)>,
}

impl PointFilter {
    pub fn new(params: OneEuroParams) -> Self {
        Self {
            params,
            state: None,
        }
    }

    /// Forgets the history, for example when the laser leaves the keyboard.
    pub fn reset(&mut self) {
        self.state = None;
    }

    /// Smooths a laser point. If either coordinate is nonfinite, returns the
    /// point unchanged and clears the history so the next finite point starts fresh.
    pub fn filter(&mut self, p: Point, now: Instant) -> Point {
        if !p.x.is_finite() || !p.y.is_finite() {
            self.reset();
            return p;
        }
        let Some((last, mut x, mut y)) = self.state else {
            self.state = Some((
                now,
                Axis {
                    value: p.x,
                    speed: 0.0,
                },
                Axis {
                    value: p.y,
                    speed: 0.0,
                },
            ));
            return p;
        };
        let dt = now.saturating_duration_since(last).as_secs_f32();
        if dt <= 0.0 {
            return Point::new(x.value, y.value);
        }
        let OneEuroParams {
            min_cutoff,
            beta,
            d_cutoff,
        } = self.params;
        for (axis, raw) in [(&mut x, p.x), (&mut y, p.y)] {
            let speed = (raw - axis.value) / dt;
            let a_d = alpha(d_cutoff, dt);
            axis.speed += a_d * (speed - axis.speed);
            let cutoff = min_cutoff + beta * axis.speed.abs();
            axis.value += alpha(cutoff, dt) * (raw - axis.value);
        }
        self.state = Some((now, x, y));
        Point::new(x.value, y.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn params() -> OneEuroParams {
        OneEuroParams {
            min_cutoff: 2.0,
            beta: 0.01,
            d_cutoff: 1.0,
        }
    }

    #[test]
    fn nonfinite_points_reset_smoothing_without_reusing_the_last_hit() {
        let t = Instant::now();
        let next = Point::new(500.0, 300.0);
        for bad in [
            Point::new(f32::NAN, 50.0),
            Point::new(50.0, f32::INFINITY),
            Point::new(f32::NEG_INFINITY, 50.0),
        ] {
            let mut filter = PointFilter::new(params());
            filter.filter(bad, t);
            let first = Point::new(10.0, 20.0);
            assert_eq!(filter.filter(first, t), first);
            let out = filter.filter(bad, t + Duration::from_millis(10));
            assert!(!out.x.is_finite() || !out.y.is_finite());
            assert_eq!(filter.filter(next, t + Duration::from_millis(20)), next);
        }
    }

    #[test]
    fn tremor_is_damped() {
        let mut f = PointFilter::new(params());
        let t0 = Instant::now();
        let mut max_dev: f32 = 0.0;
        for i in 0..180 {
            // +-6 px jitter at 45 Hz around x = 500.
            let raw = Point::new(500.0 + if i % 2 == 0 { 6.0 } else { -6.0 }, 300.0);
            let out = f.filter(raw, t0 + Duration::from_micros(11_111 * i));
            if i > 30 {
                max_dev = max_dev.max((out.x - 500.0).abs());
            }
        }
        assert!(max_dev < 3.0, "jitter after filtering: {max_dev}");
    }

    #[test]
    fn fast_moves_follow_quickly() {
        let mut f = PointFilter::new(params());
        let t0 = Instant::now();
        let mut out = Point::default();
        for i in 0..=20 {
            // 3000 px/s sweep.
            let x = 100.0 + 33.33 * i as f32;
            out = f.filter(Point::new(x, 300.0), t0 + Duration::from_micros(11_111 * i));
        }
        let target = 100.0 + 33.33 * 20.0;
        assert!((target - out.x) < 120.0, "lag {}", target - out.x);
    }
}
