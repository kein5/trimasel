//! Per-hand laser state: hover, press-lock with hysteresis, and key repeat
//! (design Section 3.3).
//!
//! - Pulling the trigger locks the hovered element. Releasing it completes
//!   the click.
//! - While the trigger is held, the laser may wander inside the element
//!   plus a cancel margin (a fraction of the element size). Moving farther,
//!   or off the keyboard, cancels the press: the neighbor never fires.
//! - Only a flick pad tracks displacement from the initial press. It can
//!   select a different vowel on that pad, never a neighboring key.
//! - Repeating keys fire after a delay and then at a fixed interval.
//! - After [`LaserPointer::suspend`] (dashboard open, headset in standby),
//!   nothing fires until the trigger has been released once.

use std::time::{Duration, Instant};

use trimasel_ui::kana::FlickDirection;
use trimasel_ui::{HitContext, Layout, Point, Target};

/// Smooth the aim for picking a key, but a short stroke can end before
/// the filter catches up. Measure both ends of the stroke on the raw ray.
#[derive(Clone, Copy)]
pub(crate) struct LaserPoint {
    pub raw: Point,
    pub aim: Point,
}

/// Tuning of one laser.
///
/// If a repeat deadline exceeds the range of [`Instant`], repeats stop for
/// that press. Releasing inside the key fires it only if no repeat fired.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaserConfig {
    pub press_threshold: f32,
    pub release_threshold: f32,
    /// Fraction of the element's width and height allowed outside it.
    pub cancel_margin: f32,
    /// Pixels of hover stickiness around the hovered element.
    pub hover_margin: f32,
    pub repeat_delay: Duration,
    pub repeat_interval: Duration,
}

impl Default for LaserConfig {
    fn default() -> Self {
        Self {
            press_threshold: 0.70,
            release_threshold: 0.40,
            cancel_margin: 0.40,
            hover_margin: 12.0,
            repeat_delay: Duration::from_millis(400),
            repeat_interval: Duration::from_millis(70),
        }
    }
}

/// What happened in one update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaserEvent {
    /// The laser moved onto a new element (light haptic pulse).
    HoverEnter(Target),
    /// The trigger locked an element (crisp haptic pulse).
    Pressed(Target),
    /// The element fires: a completed click or a repeat.
    Activate(Target),
    /// The press ended without firing.
    Cancelled(Target),
    /// The trigger was pulled while pointing at nothing on the keyboard.
    PressedOutside,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Idle,
    Flick {
        pad: usize,
        origin: Point,
        selection: Option<FlickDirection>,
    },
    Locked {
        target: Target,
        next_repeat: Option<Instant>,
        repeated: bool,
    },
    /// Waiting for the trigger to be released.
    Cancelled,
}

/// Canvas pixels, independent of the keyboard's width in the room.
/// Allow a stroke to cross one row. Moving farther cancels even if the
/// pointer comes back. Short or diagonal strokes can still be corrected.
const MAX_STROKE: f32 = 152.0;

fn flick_direction(dx: f32, dy: f32) -> Option<FlickDirection> {
    use FlickDirection::*;
    let (x, y) = (dx.abs(), dy.abs());
    let major = x.max(y);
    if major <= 28.0 {
        Some(Center)
    } else if major < 34.0 || major < x.min(y) * 1.25 {
        None
    } else if x > y {
        Some(if dx < 0.0 { Left } else { Right })
    } else {
        Some(if dy < 0.0 { Up } else { Down })
    }
}

/// One hand's laser.
#[derive(Clone, Debug)]
pub struct LaserPointer {
    config: LaserConfig,
    hover: Option<Target>,
    state: State,
    trigger_down: bool,
    /// `false` after a suspend until the trigger has been seen released.
    armed: bool,
}

/// At most this many repeats fire in one update, so a stalled frame does
/// not burst many deletions at once.
const MAX_REPEATS_PER_UPDATE: u32 = 2;

impl LaserPointer {
    pub fn new(config: LaserConfig) -> Self {
        Self {
            config,
            hover: None,
            state: State::Idle,
            trigger_down: false,
            armed: true,
        }
    }

    pub fn set_config(&mut self, config: LaserConfig) {
        self.config = config;
    }

    /// The hovered element.
    pub fn hover(&self) -> Option<Target> {
        self.hover
    }

    /// The press-locked element.
    pub fn locked(&self) -> Option<Target> {
        match self.state {
            State::Flick { pad, selection, .. } => Some(Target::FlickPad(pad, selection)),
            State::Locked { target, .. } => Some(target),
            _ => None,
        }
    }

    /// `true` while the trigger is held past the press threshold.
    pub fn trigger_down(&self) -> bool {
        self.trigger_down
    }

    /// Cancels any press without firing, clears hover, and ignores the
    /// trigger until it is released. Used when the dashboard opens, the
    /// headset enters standby, or the keyboard closes.
    pub fn suspend(&mut self) -> Option<LaserEvent> {
        let event = self.locked().map(LaserEvent::Cancelled);
        self.state = State::Idle;
        self.hover = None;
        self.armed = false;
        event
    }

    fn update_trigger(&mut self, trigger: f32) -> (bool, bool) {
        let down = if self.trigger_down {
            trigger > self.config.release_threshold
        } else {
            trigger >= self.config.press_threshold
        };
        let rising = down && !self.trigger_down;
        let falling = !down && self.trigger_down;
        self.trigger_down = down;
        (rising, falling)
    }

    fn update_hover(
        &mut self,
        point: Option<Point>,
        layout: &Layout,
        ctx: &HitContext,
    ) -> Option<LaserEvent> {
        let new = match (point, self.hover) {
            (None, _) => None,
            (Some(p), Some(h))
                if layout
                    .target_rect(h)
                    .inflate(self.config.hover_margin, self.config.hover_margin)
                    .contains(p)
                    && layout.hit(layout.target_rect(h).center(), ctx) == Some(h) =>
            {
                Some(h)
            }
            (Some(p), _) => layout.hit(p, ctx),
        };
        let changed = new != self.hover;
        self.hover = new;
        match new {
            Some(t) if changed => Some(LaserEvent::HoverEnter(t)),
            _ => None,
        }
    }

    /// Advances the laser by one frame. `point` is the laser's position on
    /// the canvas, or `None` when it misses the keyboard; `trigger` is the
    /// trigger pull from 0 to 1.
    pub fn update(
        &mut self,
        now: Instant,
        point: Option<Point>,
        trigger: f32,
        layout: &Layout,
        ctx: &HitContext,
        repeats: impl Fn(Target) -> bool,
    ) -> Vec<LaserEvent> {
        self.update_sample(
            now,
            point.map(|p| LaserPoint { raw: p, aim: p }),
            trigger,
            layout,
            ctx,
            repeats,
        )
    }

    pub(crate) fn update_sample(
        &mut self,
        now: Instant,
        sample: Option<LaserPoint>,
        trigger: f32,
        layout: &Layout,
        ctx: &HitContext,
        repeats: impl Fn(Target) -> bool,
    ) -> Vec<LaserEvent> {
        let point = sample.map(|p| p.aim);
        let mut events = Vec::new();
        if !trigger.is_finite() {
            events.extend(self.suspend());
            return events;
        }
        let (rising, falling) = self.update_trigger(trigger);
        if !self.armed {
            if trigger <= self.config.release_threshold {
                self.armed = true;
            }
            events.extend(self.update_hover(point, layout, ctx));
            return events;
        }

        match self.state {
            State::Idle => {
                events.extend(self.update_hover(point, layout, ctx));
                if rising {
                    match (self.hover, sample) {
                        (Some(target @ Target::FlickPad(pad, _)), Some(point)) => {
                            let selection = Some(FlickDirection::Center)
                                .filter(|&d| ctx.kana.and_then(|p| p.flick_char(pad, d)).is_some());
                            self.state = State::Flick {
                                pad,
                                origin: point.raw,
                                selection,
                            };
                            events.push(LaserEvent::Pressed(target));
                        }
                        (Some(target), Some(_)) => {
                            self.state = State::Locked {
                                target,
                                next_repeat: if repeats(target) {
                                    now.checked_add(self.config.repeat_delay)
                                } else {
                                    None
                                },
                                repeated: false,
                            };
                            events.push(LaserEvent::Pressed(target));
                        }
                        _ => {
                            self.state = State::Cancelled;
                            events.push(LaserEvent::PressedOutside);
                        }
                    }
                }
            }
            State::Flick {
                pad,
                origin,
                selection,
            } => {
                let target = Target::FlickPad(pad, None);
                let delta = sample
                    .map(|p| (p.raw.x - origin.x, p.raw.y - origin.y))
                    .filter(|(x, y)| x.abs() <= MAX_STROKE && y.abs() <= MAX_STROKE);
                let active = layout.hit(layout.target_rect(target).center(), ctx) == Some(target);
                let choice = delta
                    .and_then(|(x, y)| flick_direction(x, y))
                    .filter(|&d| ctx.kana.and_then(|p| p.flick_char(pad, d)).is_some());
                if active && delta.is_some() && !falling {
                    self.state = State::Flick {
                        pad,
                        origin,
                        selection: choice,
                    };
                } else {
                    if active && falling && choice.is_some() {
                        events.push(LaserEvent::Activate(Target::FlickPad(pad, choice)));
                    } else {
                        events.push(LaserEvent::Cancelled(Target::FlickPad(pad, selection)));
                    }
                    self.state = if self.trigger_down {
                        State::Cancelled
                    } else {
                        State::Idle
                    };
                    events.extend(self.update_hover(point, layout, ctx));
                }
            }
            State::Locked {
                target,
                mut next_repeat,
                repeated,
            } => {
                let rect = layout.target_rect(target);
                let zone = rect.inflate(
                    rect.w * self.config.cancel_margin,
                    rect.h * self.config.cancel_margin,
                );
                let inside = point.is_some_and(|p| zone.contains(p));
                if !inside || layout.hit(rect.center(), ctx) != Some(target) {
                    events.push(LaserEvent::Cancelled(target));
                    self.state = if self.trigger_down {
                        State::Cancelled
                    } else {
                        State::Idle
                    };
                    self.hover = None;
                    events.extend(self.update_hover(point, layout, ctx));
                } else if falling {
                    if !repeated {
                        events.push(LaserEvent::Activate(target));
                    }
                    self.state = State::Idle;
                    events.extend(self.update_hover(point, layout, ctx));
                } else {
                    let mut fired = 0;
                    while let Some(due) = next_repeat.filter(|&due| now >= due) {
                        if fired == MAX_REPEATS_PER_UPDATE {
                            // Drop the backlog instead of bursting later.
                            next_repeat = now.checked_add(self.config.repeat_interval);
                            break;
                        }
                        events.push(LaserEvent::Activate(target));
                        next_repeat = due.checked_add(self.config.repeat_interval);
                        fired += 1;
                    }
                    self.state = State::Locked {
                        target,
                        next_repeat,
                        repeated: repeated || fired > 0,
                    };
                }
            }
            State::Cancelled => {
                if !self.trigger_down {
                    self.state = State::Idle;
                }
                events.extend(self.update_hover(point, layout, ctx));
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trimasel_ui::{KeyKind, Layer};

    struct Rig {
        layout: Layout,
        laser: LaserPointer,
        t0: Instant,
    }

    impl Rig {
        fn new() -> Self {
            Self {
                layout: Layout::standard(),
                laser: LaserPointer::new(LaserConfig::default()),
                t0: Instant::now(),
            }
        }

        fn key(&self, c: char) -> Target {
            Target::Key(self.layout.find_char(Layer::Letters, c).unwrap())
        }

        fn center(&self, t: Target) -> Point {
            self.layout.target_rect(t).center()
        }

        fn step(&mut self, ms: u64, point: Option<Point>, trigger: f32) -> Vec<LaserEvent> {
            let layout = self.layout.clone();
            self.laser.update(
                self.t0 + Duration::from_millis(ms),
                point,
                trigger,
                &layout,
                &HitContext::default(),
                |t| match t {
                    Target::Key(i) => layout.keys[i].letters.repeats(),
                    _ => false,
                },
            )
        }
    }

    #[test]
    fn moving_from_the_center_to_each_visible_legend_selects_that_letter() {
        use trimasel_ui::kana::{KanaLayout, KanaPage};
        let r = Rig::new();
        let ctx = HitContext {
            kana: Some(KanaPage {
                layout: KanaLayout::Flick,
                modifier: None,
            }),
            ..Default::default()
        };
        for (i, pad) in r.layout.flick.iter().enumerate() {
            for d in FlickDirection::ALL {
                let mut laser = r.laser.clone();
                let step = |laser: &mut LaserPointer, p, t| {
                    laser.update(r.t0, Some(p), t, &r.layout, &ctx, |_| true)
                };
                step(&mut laser, pad.center(), 1.);
                let end = r.layout.flick_legend(i, d).center();
                let events = step(&mut laser, end, 0.);
                // Staying on the pad must not buzz as if it was entered again.
                if ctx.kana.unwrap().flick_char(i, d).is_some() {
                    assert_eq!(events, [LaserEvent::Activate(Target::FlickPad(i, Some(d)))]);
                } else {
                    assert!(matches!(events.as_slice(), [LaserEvent::Cancelled(_)]));
                }
            }
        }
    }

    #[test]
    fn click_fires_on_release() {
        let mut r = Rig::new();
        let g = r.key('g');
        let p = r.center(g);
        assert_eq!(r.step(0, Some(p), 0.0), vec![LaserEvent::HoverEnter(g)]);
        assert_eq!(r.step(10, Some(p), 0.9), vec![LaserEvent::Pressed(g)]);
        assert_eq!(r.step(20, Some(p), 0.5), vec![], "hysteresis keeps it held");
        assert_eq!(r.step(30, Some(p), 0.1), vec![LaserEvent::Activate(g)]);
    }

    #[test]
    fn nonfinite_trigger_cancels_without_typing_until_release() {
        for invalid in [f32::NAN, f32::NEG_INFINITY, f32::INFINITY] {
            let mut r = Rig::new();
            let g = r.key('g');
            let p = Some(r.center(g));
            r.step(0, p, 0.0);
            assert_eq!(r.step(10, p, 1.0), vec![LaserEvent::Pressed(g)]);
            assert_eq!(r.step(20, p, invalid), vec![LaserEvent::Cancelled(g)]);
            assert_eq!(r.step(30, p, 1.0), vec![LaserEvent::HoverEnter(g)]);
            assert!(r.step(40, p, 0.0).is_empty());
            assert_eq!(r.step(50, p, 1.0), vec![LaserEvent::Pressed(g)]);
            assert_eq!(r.step(60, p, 0.0), vec![LaserEvent::Activate(g)]);
        }
    }

    #[test]
    fn tremor_inside_margin_does_not_slip_to_neighbor() {
        let mut r = Rig::new();
        let (g, h) = (r.key('g'), r.key('h'));
        let rect = r.layout.target_rect(g);
        let p = r.center(g);
        r.step(0, Some(p), 0.0);
        r.step(10, Some(p), 1.0);
        // 30 % of the key width into the right neighbor.
        let drift = Point::new(rect.right() + rect.w * 0.3, p.y);
        assert_eq!(r.layout.hit(drift, &HitContext::default()), Some(h));
        assert_eq!(r.step(20, Some(drift), 1.0), vec![]);
        assert_eq!(r.laser.locked(), Some(g));
        // The locked key fires; only then does hover move to the neighbor.
        assert_eq!(
            r.step(30, Some(drift), 0.0),
            vec![LaserEvent::Activate(g), LaserEvent::HoverEnter(h)]
        );
    }

    #[test]
    fn drift_beyond_margin_cancels_instead_of_firing_neighbor() {
        let mut r = Rig::new();
        let (g, h) = (r.key('g'), r.key('h'));
        let rect = r.layout.target_rect(g);
        let p = r.center(g);
        r.step(0, Some(p), 0.0);
        r.step(10, Some(p), 1.0);
        let far = Point::new(rect.right() + rect.w * 0.45, p.y);
        assert_eq!(
            r.step(20, Some(far), 1.0),
            vec![LaserEvent::Cancelled(g), LaserEvent::HoverEnter(h)]
        );
        // Releasing over the neighbor fires nothing.
        assert_eq!(r.step(30, Some(far), 0.0), vec![]);
        // The next pull works normally.
        assert_eq!(r.step(40, Some(far), 1.0), vec![LaserEvent::Pressed(h)]);
    }

    #[test]
    fn leaving_the_keyboard_cancels() {
        let mut r = Rig::new();
        let g = r.key('g');
        let p = r.center(g);
        r.step(0, Some(p), 0.0);
        r.step(10, Some(p), 1.0);
        assert_eq!(r.step(20, None, 1.0), vec![LaserEvent::Cancelled(g)]);
        assert_eq!(r.step(30, Some(p), 1.0), vec![LaserEvent::HoverEnter(g)]);
        assert_eq!(r.step(40, Some(p), 0.0), vec![], "no click after cancel");
    }

    #[test]
    fn backspace_repeats_after_delay_and_letters_do_not() {
        let mut r = Rig::new();
        let bs = Target::Key(
            r.layout
                .find_key(Layer::Letters, KeyKind::Backspace)
                .unwrap(),
        );
        let p = r.center(bs);
        r.step(0, Some(p), 0.0);
        r.step(0, Some(p), 1.0);
        let mut fired = Vec::new();
        for ms in (10..=700).step_by(10) {
            for e in r.step(ms, Some(p), 1.0) {
                if e == LaserEvent::Activate(bs) {
                    fired.push(ms);
                }
            }
        }
        assert_eq!(fired.first(), Some(&400), "first repeat after 400 ms");
        assert_eq!(fired[1] - fired[0], 70);
        assert_eq!(fired.len(), 1 + (700 - 400) / 70);
        assert_eq!(
            r.step(710, Some(p), 0.0),
            vec![],
            "no extra fire on release"
        );

        let g = r.key('g');
        let pg = r.center(g);
        r.step(800, Some(pg), 0.0);
        r.step(810, Some(pg), 1.0);
        for ms in (820..=2000).step_by(10) {
            assert!(
                r.step(ms, Some(pg), 1.0).is_empty(),
                "letters do not repeat"
            );
        }
        assert_eq!(r.step(2010, Some(pg), 0.0), vec![LaserEvent::Activate(g)]);
    }

    #[test]
    fn unrepresentable_repeat_delay_preserves_the_release_click() {
        let mut r = Rig::new();
        r.laser.config.repeat_delay = Duration::MAX;
        let bs = Target::Key(
            r.layout
                .find_key(Layer::Letters, KeyKind::Backspace)
                .unwrap(),
        );
        let p = Some(r.center(bs));
        r.step(0, p, 0.0);
        assert_eq!(r.step(10, p, 1.0), vec![LaserEvent::Pressed(bs)]);
        assert!(r.step(1000, p, 1.0).is_empty());
        assert_eq!(r.step(1010, p, 0.0), vec![LaserEvent::Activate(bs)]);
    }

    #[test]
    fn unrepresentable_repeat_interval_keeps_only_the_first_repeat() {
        let mut r = Rig::new();
        r.laser.config.repeat_interval = Duration::MAX;
        let bs = Target::Key(
            r.layout
                .find_key(Layer::Letters, KeyKind::Backspace)
                .unwrap(),
        );
        let p = Some(r.center(bs));
        r.step(0, p, 0.0);
        r.step(10, p, 1.0);
        assert_eq!(r.step(410, p, 1.0), vec![LaserEvent::Activate(bs)]);
        assert!(r.step(1000, p, 1.0).is_empty());
        assert!(r.step(1010, p, 0.0).is_empty());
    }

    #[test]
    fn short_backspace_press_fires_once_on_release() {
        let mut r = Rig::new();
        let bs = Target::Key(
            r.layout
                .find_key(Layer::Letters, KeyKind::Backspace)
                .unwrap(),
        );
        let p = r.center(bs);
        r.step(0, Some(p), 0.0);
        r.step(0, Some(p), 1.0);
        assert_eq!(r.step(150, Some(p), 0.0), vec![LaserEvent::Activate(bs)]);
    }

    #[test]
    fn resuming_from_idle_requires_reaching_the_release_threshold() {
        let mut r = Rig::new();
        let g = r.key('g');
        let p = Some(r.center(g));
        assert_eq!(r.laser.suspend(), None);
        assert_eq!(r.step(0, p, 0.55), vec![LaserEvent::HoverEnter(g)]);
        assert!(r.step(10, p, 1.0).is_empty());
        assert!(r.step(20, p, 0.40).is_empty());
        assert_eq!(r.step(30, p, 1.0), vec![LaserEvent::Pressed(g)]);
        assert_eq!(r.step(40, p, 0.0), vec![LaserEvent::Activate(g)]);
    }

    #[test]
    fn suspend_cancels_and_waits_for_release() {
        let mut r = Rig::new();
        let g = r.key('g');
        let p = r.center(g);
        r.step(0, Some(p), 0.0);
        r.step(10, Some(p), 1.0);
        assert_eq!(r.laser.suspend(), Some(LaserEvent::Cancelled(g)));
        // The runtime reports a released trigger while the dashboard is
        // open, then the still-held trigger when it closes.
        assert_eq!(r.step(20, Some(p), 1.0), vec![LaserEvent::HoverEnter(g)]);
        assert_eq!(r.step(30, Some(p), 1.0), vec![]);
        assert_eq!(
            r.step(40, Some(p), 0.0),
            vec![],
            "release after suspend does not click"
        );
        assert_eq!(r.step(50, Some(p), 1.0), vec![LaserEvent::Pressed(g)]);
    }

    #[test]
    fn disappearing_candidate_cancels_a_held_press_until_release() {
        let mut r = Rig::new();
        let target = Target::Candidate(0);
        let point = Some(r.center(target));
        let mut step = |ms, trigger, strip_candidates| {
            r.laser.update(
                r.t0 + Duration::from_millis(ms),
                point,
                trigger,
                &r.layout,
                &HitContext {
                    strip_candidates,
                    ..HitContext::default()
                },
                |_| false,
            )
        };
        assert_eq!(step(0, 0.0, 1), vec![LaserEvent::HoverEnter(target)]);
        assert_eq!(step(10, 0.9, 1), vec![LaserEvent::Pressed(target)]);
        assert_eq!(step(20, 0.9, 0), vec![LaserEvent::Cancelled(target)]);
        assert_eq!(step(30, 0.9, 1), vec![LaserEvent::HoverEnter(target)]);
        assert!(step(40, 0.0, 1).is_empty());
        assert_eq!(step(50, 0.9, 1), vec![LaserEvent::Pressed(target)]);
        assert_eq!(step(60, 0.0, 1), vec![LaserEvent::Activate(target)]);
    }

    #[test]
    fn pull_outside_is_reported() {
        let mut r = Rig::new();
        assert_eq!(r.step(0, None, 1.0), vec![LaserEvent::PressedOutside]);
        assert_eq!(r.step(10, None, 1.0), vec![]);
    }
}
