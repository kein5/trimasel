//! Keyboard placement (design Sections 3.2 and 3.8): play-space fixed,
//! head-follow, and controller-attached modes, grip dragging, resizing, and
//! recentering.

use trimasel_vr::{FrameInput, Hand, Pose, Vec3};

use crate::settings::{PlacementMode, PlacementSettings};

/// The default spot relative to a level head frame: `distance` meters away
/// and `below_eye_deg` degrees below eye level, tilted to face your eyes.
pub fn default_head_offset(settings: &PlacementSettings) -> Pose {
    let phi = settings.below_eye_deg.to_radians();
    let (s, c) = phi.sin_cos();
    let d = settings.distance_m;
    Pose::from_axes(
        Vec3::X,
        Vec3::new(0.0, c, -s),
        Vec3::new(0.0, s, c),
        Vec3::new(0.0, -d * s, -d * c),
    )
}

/// The default spot relative to the anchor controller: above it and tilted
/// toward you.
pub fn default_hand_offset() -> Pose {
    let mut p = Pose::rotation_x(-0.6);
    p.set_position(Vec3::new(0.0, 0.11, -0.05));
    p
}

/// The head pose without pitch and roll.
pub fn level_head(hmd: &Pose) -> Pose {
    Pose::from_yaw(hmd.yaw(), hmd.position())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    /// Keyboard pose in the grabbing controller's frame.
    Move { hand: Hand, grab: Pose },
    Resize {
        start_span: f32,
        start_width: f32,
        preview: f32,
    },
}

fn tracked_span(input: &FrameInput) -> Option<f32> {
    input.hmd?;
    let [left, right] = input.controllers;
    if !left.connected || !right.connected {
        return None;
    }
    let span = (left.aim?.position() - right.aim?.position()).length();
    span.is_finite().then_some(span)
}

/// Where the keyboard is and how it moves.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    mode: PlacementMode,
    anchor: Hand,
    pose: Option<Pose>,
    head_offset: Pose,
    hand_offset: Pose,
    drag: Option<Drag>,
    // Like drag offsets, width changes last only for this session.
    width_m: Option<f32>,
    anchored_width_m: Option<f32>,
}

impl Placement {
    pub fn new(settings: &PlacementSettings) -> Self {
        Self {
            mode: settings.mode,
            anchor: settings.anchor_hand.into(),
            pose: None,
            head_offset: default_head_offset(settings),
            hand_offset: default_hand_offset(),
            drag: None,
            width_m: None,
            anchored_width_m: None,
        }
    }

    pub fn mode(&self) -> PlacementMode {
        self.mode
    }

    /// The controller the keyboard attaches to in controller mode.
    pub fn anchor(&self) -> Hand {
        self.anchor
    }

    /// Current keyboard pose, once known.
    pub fn pose(&self) -> Option<Pose> {
        self.pose
    }

    /// The hand moving the keyboard, if any.
    pub fn dragging(&self) -> Option<Hand> {
        match self.drag {
            Some(Drag::Move { hand, .. }) => Some(hand),
            _ => None,
        }
    }

    pub(crate) fn held_by(&self, hand: Hand) -> bool {
        self.dragging() == Some(hand) || matches!(self.drag, Some(Drag::Resize { .. }))
    }

    /// Width in meters for the current mode.
    pub fn width(&self, settings: &PlacementSettings) -> f32 {
        if let Some(Drag::Resize { preview, .. }) = self.drag {
            return preview;
        }
        match self.mode {
            PlacementMode::Controller => self.anchored_width_m.unwrap_or(settings.anchored_width_m),
            _ => self.width_m.unwrap_or(settings.width_m),
        }
    }

    /// Curvature for the current mode (flat when attached to a hand).
    pub fn curvature(&self, settings: &PlacementSettings) -> f32 {
        match self.mode {
            PlacementMode::Controller => 0.0,
            _ => settings.curvature,
        }
    }

    /// Puts the keyboard back in front of you (the `Recenter` button).
    pub fn recenter(&mut self, input: &FrameInput, settings: &PlacementSettings) {
        self.drag = None;
        self.head_offset = default_head_offset(settings);
        self.hand_offset = default_hand_offset();
        let target = match self.mode {
            PlacementMode::Controller => self.anchor_pose(input).map(|a| a.then(&self.hand_offset)),
            _ => input.hmd.map(|h| level_head(&h).then(&self.head_offset)),
        };
        self.pose = match self.mode {
            PlacementMode::Playspace => target,
            PlacementMode::Head | PlacementMode::Controller => target.or(self.pose),
        };
    }

    /// Updates the pose when the keyboard opens. Playspace mode spawns at the
    /// default spot in front of you; head and controller modes snap to the
    /// current head or anchor pose while keeping any offset saved by a drag.
    pub fn on_open(&mut self, input: &FrameInput, settings: &PlacementSettings) {
        self.drag = None;
        match self.mode {
            PlacementMode::Playspace => self.recenter(input, settings),
            PlacementMode::Head => {
                if let Some(h) = input.hmd {
                    self.pose = Some(level_head(&h).then(&self.head_offset));
                }
            }
            PlacementMode::Controller => {
                if let Some(a) = self.anchor_pose(input) {
                    self.pose = Some(a.then(&self.hand_offset));
                }
            }
        }
    }

    /// Switches mode, keeping the keyboard where it is when that makes
    /// sense (head mode keeps the current offset to your head).
    pub fn set_mode(
        &mut self,
        mode: PlacementMode,
        input: &FrameInput,
        settings: &PlacementSettings,
    ) {
        self.drag = None;
        self.mode = mode;
        match mode {
            PlacementMode::Playspace => {}
            PlacementMode::Head => {
                if let (Some(h), Some(p)) = (input.hmd, self.pose) {
                    self.head_offset = level_head(&h).inverse().then(&p);
                }
            }
            PlacementMode::Controller => {
                self.hand_offset = default_hand_offset();
                if let Some(a) = self.anchor_pose(input) {
                    self.pose = Some(a.then(&self.hand_offset));
                }
            }
        }
        if self.pose.is_none() {
            self.recenter(input, settings);
        }
    }

    fn anchor_pose(&self, input: &FrameInput) -> Option<Pose> {
        let c = input.controller(self.anchor);
        c.connected.then_some(c.aim).flatten()
    }

    /// Starts a grip drag with `hand`. Returns `false` when there is no
    /// keyboard pose yet.
    pub fn begin_drag(&mut self, hand: Hand, controller: &Pose) -> bool {
        let Some(pose) = self.pose else {
            return false;
        };
        self.drag = Some(Drag::Move {
            hand,
            grab: controller.inverse().then(&pose),
        });
        true
    }

    /// Called once per fresh grip on the bar, including simultaneous grabs.
    pub(crate) fn grip_bar(
        &mut self,
        hand: Hand,
        input: &FrameInput,
        settings: &PlacementSettings,
    ) -> bool {
        let Some(aim) = input.controller(hand).aim else {
            return false;
        };
        if self.drag.is_none() {
            return self.begin_drag(hand, &aim);
        }
        if self.dragging() != Some(hand.other()) || !input.controller(hand.other()).grip {
            return false;
        }
        // Nearly coincident controllers give an unstable scale factor.
        let Some(start_span) = tracked_span(input).filter(|&span| span >= 0.05) else {
            return false;
        };
        let start_width = self.width(settings);
        self.drag = Some(Drag::Resize {
            start_span,
            start_width,
            preview: start_width,
        });
        true
    }

    /// Ends a drag and keeps the new spot in the current mode.
    pub fn end_drag(&mut self, input: &FrameInput) {
        let Some(drag) = self.drag.take() else { return };
        if let Drag::Resize { preview, .. } = drag {
            match self.mode {
                PlacementMode::Controller => self.anchored_width_m = Some(preview),
                _ => self.width_m = Some(preview),
            }
        }
        let Some(pose) = self.pose else { return };
        match self.mode {
            PlacementMode::Playspace => {}
            PlacementMode::Head => {
                if let Some(h) = input.hmd {
                    self.head_offset = level_head(&h).inverse().then(&pose);
                }
            }
            PlacementMode::Controller => {
                if let Some(a) = self.anchor_pose(input) {
                    self.hand_offset = a.inverse().then(&pose);
                }
            }
        }
    }

    /// Drops a drag without changing the stored offsets (for example when
    /// the dashboard opens).
    pub fn cancel_drag(&mut self) {
        self.drag = None;
    }

    /// Computes this frame's keyboard pose. `dt` is the frame time in
    /// seconds.
    pub fn update(
        &mut self,
        input: &FrameInput,
        dt: f32,
        settings: &PlacementSettings,
    ) -> Option<Pose> {
        if self.pose.is_none() {
            self.recenter(input, settings);
        }
        match &mut self.drag {
            Some(Drag::Move { hand, grab }) => {
                let c = input.controller(*hand);
                if let (true, Some(aim)) = (c.connected, c.aim) {
                    self.pose = Some(aim.then(grab).orthonormalized());
                }
                return self.pose;
            }
            Some(Drag::Resize {
                start_span,
                start_width,
                preview,
            }) => {
                // A missing pose can look like a release. Never commit that frame.
                let Some(span) = tracked_span(input) else {
                    self.cancel_drag();
                    return self.pose;
                };
                if input.controllers.iter().all(|c| c.grip) {
                    *preview = self.mode.clamp_width(*start_width * (span / *start_span));
                } else {
                    self.end_drag(input);
                    // Rebase the remaining grip so the keyboard doesn't jump.
                    for hand in Hand::ALL {
                        let c = input.controller(hand);
                        if c.grip
                            && let Some(aim) = c.aim
                        {
                            self.begin_drag(hand, &aim);
                        }
                    }
                }
                return self.pose;
            }
            None => {}
        }
        match self.mode {
            PlacementMode::Playspace => {}
            PlacementMode::Head => {
                if let (Some(h), Some(current)) = (input.hmd, self.pose) {
                    let target = level_head(&h).then(&self.head_offset);
                    let t = if settings.follow_time_s <= 0.0 {
                        1.0
                    } else {
                        1.0 - (-dt.max(0.0) / settings.follow_time_s).exp()
                    };
                    // Opposite axes stall linear interpolation during a half turn.
                    let yaw = target.then(&current.inverse()).yaw();
                    let mut from = Pose::rotation_y(yaw * t).then(&current);
                    let mut to = Pose::rotation_y(yaw * (t - 1.0)).then(&target);
                    from.set_position(current.position());
                    to.set_position(target.position());
                    self.pose = Some(from.approach(&to, t));
                }
            }
            PlacementMode::Controller => {
                if let Some(a) = self.anchor_pose(input) {
                    self.pose = Some(a.then(&self.hand_offset));
                }
            }
        }
        self.pose
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trimasel_vr::{ControllerSample, MockVrBackend};

    fn input() -> FrameInput {
        MockVrBackend::new().frame
    }

    fn close(a: Vec3, b: Vec3, tol: f32) -> bool {
        (a - b).length() < tol
    }

    #[test]
    fn default_spot_is_in_range_below_eye_level_and_faces_you() {
        let s = PlacementSettings::default();
        let mut p = Placement::new(&s);
        let f = input();
        let pose = p.update(&f, 0.011, &s).unwrap();
        let eye = f.hmd.unwrap().position();
        let to_kb = pose.position() - eye;
        let dist = to_kb.length();
        assert!((0.65..=0.85).contains(&dist), "distance {dist}");
        let below = (-to_kb.y / dist).asin().to_degrees();
        assert!((15.0..=25.0).contains(&below), "below eye {below}");
        // The front (+Z) points back at the eye.
        let facing = pose
            .z_axis()
            .dot((eye - pose.position()).normalized().unwrap());
        assert!(facing > 0.999, "facing {facing}");
    }

    #[test]
    fn playspace_mode_stays_put_when_you_turn() {
        let s = PlacementSettings::default();
        let mut p = Placement::new(&s);
        let mut f = input();
        let first = p.update(&f, 0.011, &s).unwrap();
        f.hmd = Some(Pose::from_yaw(1.2, Vec3::new(0.3, 1.5, 0.2)));
        let later = p.update(&f, 0.011, &s).unwrap();
        assert_eq!(first, later);
        p.recenter(&f, &s);
        let moved = p.pose().unwrap();
        let expected = level_head(&f.hmd.unwrap()).then(&default_head_offset(&s));
        assert!(close(moved.position(), expected.position(), 1e-5));
    }

    #[test]
    fn head_mode_follows_heading_smoothly() {
        let s = PlacementSettings::default();
        let mut p = Placement::new(&s);
        let mut f = input();
        p.update(&f, 0.011, &s);
        p.set_mode(PlacementMode::Head, &f, &s);
        f.hmd = Some(Pose::from_yaw(0.8, Vec3::new(0.0, 1.6, 0.0)));
        let step = p.update(&f, 0.011, &s).unwrap();
        let target = level_head(&f.hmd.unwrap()).then(&default_head_offset(&s));
        let start_gap = (target.position()
            - level_head(&input().hmd.unwrap())
                .then(&default_head_offset(&s))
                .position())
        .length();
        let gap = (target.position() - step.position()).length();
        assert!(gap < start_gap && gap > 0.0, "moves part of the way");
        let mut last = step;
        for _ in 0..200 {
            last = p.update(&f, 0.011, &s).unwrap();
        }
        assert!(close(last.position(), target.position(), 1e-3));
        // Pitching the head does not tilt the keyboard.
        f.hmd = Some(Pose::from_yaw(0.8, Vec3::new(0.0, 1.6, 0.0)).then(&Pose::rotation_x(0.5)));
        for _ in 0..200 {
            last = p.update(&f, 0.011, &s).unwrap();
        }
        assert!(close(last.position(), target.position(), 1e-3));
    }

    #[test]
    fn head_follow_turns_the_keyboard_after_a_half_turn() {
        let s = PlacementSettings::default();
        let mut p = Placement::new(&s);
        let mut f = input();
        let start = p.update(&f, 0.011, &s).unwrap();
        p.set_mode(PlacementMode::Head, &f, &s);
        let head = f.hmd.unwrap().then(&Pose::rotation_y(std::f32::consts::PI));
        f.hmd = Some(head);
        let target = level_head(&head).then(&default_head_offset(&s));
        let step = p.update(&f, 0.011, &s).unwrap();
        assert!(!close(step.x_axis(), start.x_axis(), 1e-3));
        assert!(!close(step.x_axis(), target.x_axis(), 1e-3));

        for _ in 0..200 {
            p.update(&f, 0.011, &s);
        }
        let end = p.pose().unwrap();
        assert!(close(end.position(), target.position(), 1e-3));
        assert!(close(end.forward(), target.forward(), 1e-3));

        assert!(p.begin_drag(Hand::Right, &Pose::IDENTITY));
        f.controllers[Hand::Right.index()].aim = Some(Pose::rotation_x(0.3));
        let tilted = p.update(&f, 0.011, &s).unwrap();
        p.end_drag(&f);
        f.hmd = input().hmd;
        let turning = p.update(&f, 0.011, &s).unwrap();
        assert!((turning.forward().y - tilted.forward().y).abs() < 1e-5);
    }

    #[test]
    fn controller_mode_rides_on_the_anchor_hand() {
        let s = PlacementSettings::default();
        let mut p = Placement::new(&s);
        let mut f = input();
        p.update(&f, 0.011, &s);
        p.set_mode(PlacementMode::Controller, &f, &s);
        assert_eq!(p.width(&s), s.anchored_width_m);
        assert_eq!(p.curvature(&s), 0.0);
        let hand = Pose::from_yaw(0.4, Vec3::new(-0.3, 1.0, -0.3));
        f.controllers[Hand::Left.index()] = ControllerSample {
            connected: true,
            aim: Some(hand),
            ..ControllerSample::default()
        };
        let pose = p.update(&f, 0.011, &s).unwrap();
        assert!(close(
            pose.position(),
            hand.then(&default_hand_offset()).position(),
            1e-5
        ));
    }

    #[test]
    fn grip_drag_moves_and_rotates_then_sticks() {
        let s = PlacementSettings::default();
        let mut p = Placement::new(&s);
        let mut f = input();
        let start = p.update(&f, 0.011, &s).unwrap();
        let grab_at = Pose::from_yaw(0.0, Vec3::new(0.2, 1.1, -0.3));
        assert!(p.begin_drag(Hand::Right, &grab_at));
        let moved_to = Pose::from_yaw(0.5, Vec3::new(0.4, 1.2, -0.2));
        f.controllers[Hand::Right.index()].aim = Some(moved_to);
        let during = p.update(&f, 0.011, &s).unwrap();
        let expected = moved_to.then(&grab_at.inverse().then(&start));
        assert!(close(during.position(), expected.position(), 1e-4));
        assert!(close(during.forward(), expected.forward(), 1e-4));
        p.end_drag(&f);
        assert_eq!(p.dragging(), None);
        f.controllers[Hand::Right.index()].aim = Some(grab_at);
        let after = p.update(&f, 0.011, &s).unwrap();
        assert!(
            close(after.position(), during.position(), 1e-6),
            "stays where you left it"
        );
    }
}
