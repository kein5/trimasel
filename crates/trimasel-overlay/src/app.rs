//! The overlay application loop, generic over [`VrBackend`].
//!
//! One `tick` per runtime frame: read input, place the keyboard, run both
//! lasers, send activated keys to the controller, re-render the canvas only
//! when what it shows changed, and move the small pointer and beam
//! overlays. The same code runs against OpenVR on Windows and against
//! [`trimasel_vr::MockVrBackend`] in tests.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use trimasel_ui::{
    Color, KeyboardView, Layout, PlacementView, Renderer, RgbaImage, Strings, Target, Theme,
    beam_image, pointer_image,
};
use trimasel_vr::{
    FrameInput, Hand, HapticPulse, Hit, OverlayId, OverlaySpec, Pose, Ray, Texture, Vec3,
    VrBackend, VrError,
};

use crate::controller::{AppCommand, KeyboardController};
use crate::laser::{LaserConfig, LaserEvent, LaserPointer};
use crate::one_euro::{OneEuroParams, PointFilter};
use crate::placement::Placement;
use crate::settings::{PlacementMode, Settings, UiLanguage};

/// Overlay keys (stable identifiers registered with the runtime).
pub const KEYBOARD_KEY: &str = "trimasel.keyboard";
const POINTER_KEYS: [&str; 2] = ["trimasel.pointer.left", "trimasel.pointer.right"];
const BEAM_KEYS: [&str; 2] = ["trimasel.beam.left", "trimasel.beam.right"];
const LAUNCHER_KEY: &str = "trimasel.launcher";

const POINTER_WIDTH_M: f32 = 0.028;
const BEAM_WIDTH_M: f32 = 0.005;
/// Beam texture size; its aspect ratio sets the beam length
/// (`BEAM_WIDTH_M * 400 / 8` = 0.25 m from the controller).
const BEAM_TEXTURE: (u32, u32) = (8, 400);
const LAUNCHER_WIDTH_M: f32 = 0.07;
/// Pointer sits this far in front of the surface to avoid z-fighting.
const POINTER_LIFT_M: f32 = 0.003;

/// What the caller should do after a tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickOutcome {
    Continue,
    /// The runtime asked TRIMASEL to exit, or the user chose "erase saved
    /// data and quit" in the menu.
    Exit,
}

fn laser_config(s: &Settings) -> LaserConfig {
    LaserConfig {
        press_threshold: s.laser.press_threshold,
        release_threshold: s.laser.release_threshold,
        cancel_margin: s.laser.cancel_margin,
        hover_margin: s.laser.hover_margin_px,
        repeat_delay: Duration::from_millis(u64::from(s.key_repeat.delay_ms)),
        repeat_interval: Duration::from_millis(u64::from(s.key_repeat.interval_ms)),
    }
}

fn filter_params(s: &Settings) -> OneEuroParams {
    OneEuroParams {
        min_cutoff: s.laser.smoothing_min_cutoff_hz,
        beta: s.laser.smoothing_beta,
        d_cutoff: 1.0,
    }
}

/// A pose at `point` whose `+Z` axis is `normal`.
fn facing(point: Vec3, normal: Vec3) -> Pose {
    let z = normal.normalized().unwrap_or(Vec3::Z);
    let x = Vec3::Y.cross(z).normalized().unwrap_or(Vec3::X);
    let y = z.cross(x);
    Pose::from_axes(x, y, z, point)
}

/// The beam overlay pose: a strip from the controller along the ray,
/// turned around its long axis to face the headset.
fn beam_pose(ray: &Ray, length: f32, eye: Option<Vec3>) -> Pose {
    let y = ray.direction;
    let center = ray.at(length / 2.0);
    let toward_eye = eye.map(|e| e - center).unwrap_or(Vec3::Z);
    let x = y
        .cross(toward_eye)
        .normalized()
        .or_else(|| y.cross(Vec3::Y).normalized())
        .unwrap_or(Vec3::X);
    let z = x.cross(y);
    Pose::from_axes(x, y, z, center)
}

/// The keyboard overlay application.
pub struct OverlayApp<B: VrBackend> {
    backend: B,
    layout: Layout,
    theme: Theme,
    strings: Strings,
    renderer: Renderer,
    settings: Settings,
    settings_path: Option<PathBuf>,
    keyboard: OverlayId,
    pointers: [OverlayId; 2],
    beams: [OverlayId; 2],
    launcher: OverlayId,
    controller: KeyboardController,
    lasers: [LaserPointer; 2],
    filters: [PointFilter; 2],
    hits: [Option<Hit>; 2],
    placement: Placement,
    applied_pose: Option<Pose>,
    applied_shape: Option<(f32, f32)>,
    visible: bool,
    suspended: bool,
    last_view: Option<KeyboardView>,
    last_tick: Option<Instant>,
    prev_grip: [bool; 2],
    prev_trigger: [bool; 2],
    last_frame: FrameInput,
    /// The keyboard was hidden and is on screen only because an
    /// application opened a field; it hides again when that field closes.
    shown_for_remote: bool,
    /// The menu asked TRIMASEL to quit.
    exit_requested: bool,
    /// Last settings save error, for logs.
    pub settings_error: Option<String>,
}

impl<B: VrBackend> std::fmt::Debug for OverlayApp<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OverlayApp")
            .field("runtime", &self.backend.runtime_name())
            .field("visible", &self.visible)
            .field("mode", &self.placement.mode())
            .finish()
    }
}

impl<B: VrBackend> OverlayApp<B> {
    /// Creates the overlays and shows the keyboard.
    pub fn new(
        mut backend: B,
        mut controller: KeyboardController,
        renderer: Renderer,
        settings: Settings,
        settings_path: Option<PathBuf>,
    ) -> Result<Self, VrError> {
        let settings = settings.sanitized();
        let strings = match settings.language {
            UiLanguage::Japanese => Strings::japanese(),
            UiLanguage::English => Strings::english(),
        };
        let theme = Theme::default();
        let layout = Layout::standard();
        controller.configure(settings.language, &layout);
        controller.menu.conversion = settings.conversion;
        let placement = Placement::new(&settings.placement);

        let keyboard = backend.create_overlay(&OverlaySpec {
            key: KEYBOARD_KEY.into(),
            name: "TRIMASEL Keyboard".into(),
            width_m: placement.width(&settings.placement),
            sort_order: 10,
        })?;
        let mut pointers = [OverlayId(0); 2];
        let mut beams = [OverlayId(0); 2];
        for hand in Hand::ALL {
            let i = hand.index();
            let color = theme.hand[i];
            pointers[i] = backend.create_overlay(&OverlaySpec {
                key: POINTER_KEYS[i].into(),
                name: "TRIMASEL Pointer".into(),
                width_m: POINTER_WIDTH_M,
                sort_order: 30,
            })?;
            upload(&mut backend, pointers[i], &pointer_image(color, 64))?;
            beams[i] = backend.create_overlay(&OverlaySpec {
                key: BEAM_KEYS[i].into(),
                name: "TRIMASEL Laser".into(),
                width_m: BEAM_WIDTH_M,
                sort_order: 20,
            })?;
            upload(
                &mut backend,
                beams[i],
                &beam_image(color, BEAM_TEXTURE.0, BEAM_TEXTURE.1),
            )?;
        }
        let launcher = backend.create_overlay(&OverlaySpec {
            key: LAUNCHER_KEY.into(),
            name: "TRIMASEL Launcher".into(),
            width_m: LAUNCHER_WIDTH_M,
            sort_order: 10,
        })?;

        let mut app = Self {
            backend,
            layout,
            theme,
            strings,
            renderer,
            lasers: [
                LaserPointer::new(laser_config(&settings)),
                LaserPointer::new(laser_config(&settings)),
            ],
            filters: [
                PointFilter::new(filter_params(&settings)),
                PointFilter::new(filter_params(&settings)),
            ],
            settings,
            settings_path,
            keyboard,
            pointers,
            beams,
            launcher,
            controller,
            hits: [None; 2],
            placement,
            applied_pose: None,
            applied_shape: None,
            visible: false,
            suspended: false,
            last_view: None,
            last_tick: None,
            prev_grip: [false; 2],
            prev_trigger: [false; 2],
            last_frame: FrameInput::default(),
            shown_for_remote: false,
            exit_requested: false,
            settings_error: None,
        };
        let launcher_image = app.launcher_image();
        upload(&mut app.backend, app.launcher, &launcher_image)?;
        app.render_if_changed()?;
        app.open()?;
        Ok(app)
    }

    fn launcher_image(&mut self) -> RgbaImage {
        use trimasel_ui::{Align, Item, Rect, Scene, TextStyle};
        let size = 160.0;
        self.renderer.render(&Scene {
            width: 160,
            height: 160,
            background: Color::rgba(0, 0, 0, 0),
            items: vec![
                Item::Fill {
                    rect: Rect::new(6.0, 6.0, size - 12.0, size - 12.0),
                    radius: 36.0,
                    color: self.theme.key_action,
                },
                Item::Stroke {
                    rect: Rect::new(8.0, 8.0, size - 16.0, size - 16.0),
                    radius: 34.0,
                    color: self.theme.focus,
                    width: 5.0,
                },
                Item::Text {
                    rect: Rect::new(0.0, 0.0, size, size),
                    text: self.strings.launcher.clone(),
                    style: TextStyle {
                        size: 84.0,
                        weight: 700,
                        color: self.theme.legend,
                        align: Align::Center,
                        fit: false,
                    },
                },
            ],
        })
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    pub fn controller(&self) -> &KeyboardController {
        &self.controller
    }

    pub fn controller_mut(&mut self) -> &mut KeyboardController {
        &mut self.controller
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn placement(&self) -> &Placement {
        &self.placement
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn keyboard_overlay(&self) -> OverlayId {
        self.keyboard
    }

    pub fn launcher_overlay(&self) -> OverlayId {
        self.launcher
    }

    pub fn pointer_overlay(&self, hand: Hand) -> OverlayId {
        self.pointers[hand.index()]
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// The view currently on the keyboard texture.
    pub fn shown_view(&self) -> Option<&KeyboardView> {
        self.last_view.as_ref()
    }

    /// Shows the keyboard. The draft, if any, is still there (D6).
    pub fn open(&mut self) -> Result<(), VrError> {
        if self.visible {
            return Ok(());
        }
        self.visible = true;
        self.controller.on_open();
        // Each opening spawns in front of you (design Section 3.2).
        if self.placement.mode() == PlacementMode::Playspace {
            let frame = self.last_frame;
            self.placement.recenter(&frame, &self.settings.placement);
        }
        for l in &mut self.lasers {
            // A trigger still held from the launcher click must not press
            // the key under it.
            l.suspend();
        }
        self.backend.set_visible(self.launcher, false)?;
        self.backend.set_visible(self.keyboard, true)?;
        Ok(())
    }

    /// Hides the keyboard and keeps the draft (D6).
    pub fn close(&mut self) -> Result<(), VrError> {
        if !self.visible {
            return Ok(());
        }
        self.visible = false;
        self.shown_for_remote = false;
        self.controller.on_close();
        self.placement.cancel_drag();
        for l in &mut self.lasers {
            l.suspend();
        }
        for f in &mut self.filters {
            f.reset();
        }
        self.hits = [None; 2];
        self.backend.set_visible(self.keyboard, false)?;
        for hand in Hand::ALL {
            self.backend
                .set_visible(self.pointers[hand.index()], false)?;
            self.backend.set_visible(self.beams[hand.index()], false)?;
        }
        Ok(())
    }

    fn haptic(&mut self, hand: Hand, us: u32, amplitude: f32) {
        if self.settings.haptics.enabled && us > 0 && amplitude > 0.0 {
            self.backend.haptic(
                hand,
                HapticPulse {
                    duration: Duration::from_micros(u64::from(us)),
                    amplitude,
                },
            );
        }
    }

    fn aim_ray(&self, aim: &Pose) -> Ray {
        let pitch = self.settings.laser.ray_pitch_deg.to_radians();
        let pose = if pitch == 0.0 {
            *aim
        } else {
            aim.then(&Pose::rotation_x(pitch))
        };
        Ray::from_pose(&pose)
    }

    fn save_settings(&mut self) {
        if let Some(path) = &self.settings_path {
            self.settings_error = self.settings.save_atomic(path).err().map(|e| e.to_string());
        }
    }

    fn run_command(&mut self, cmd: AppCommand, input: &FrameInput) -> Result<(), VrError> {
        match cmd {
            AppCommand::Close => {
                self.close()?;
                self.tick_launcher(input)?;
            }
            AppCommand::SaveConversion(preferences) => {
                self.settings.conversion = preferences;
                self.save_settings();
                if self.settings_error.is_some() {
                    self.controller.menu.save_failed();
                }
            }
            AppCommand::Recenter => self.placement.recenter(input, &self.settings.placement),
            AppCommand::CyclePlacement => {
                let next = self.placement.mode().next();
                self.placement
                    .set_mode(next, input, &self.settings.placement);
                self.settings.placement.mode = next;
                self.save_settings();
            }
            AppCommand::Show => {
                if !self.visible {
                    self.open()?;
                    self.shown_for_remote = true;
                }
            }
            AppCommand::Hide => {
                if self.shown_for_remote {
                    self.close()?;
                    self.tick_launcher(input)?;
                }
            }
            AppCommand::Exit => self.exit_requested = true,
        }
        Ok(())
    }

    fn compose_view(&self) -> KeyboardView {
        let mut v = self.controller.view();
        for hand in Hand::ALL {
            let i = hand.index();
            v.hover[i] = self.lasers[i].hover();
            v.pressed[i] = self.lasers[i].locked();
            if self.placement.dragging() == Some(hand) {
                v.pressed[i] = Some(Target::DragBar);
            }
        }
        v.placement = match self.placement.mode() {
            PlacementMode::Playspace => PlacementView::Playspace,
            PlacementMode::Head => PlacementView::Head,
            PlacementMode::Controller => PlacementView::Hand,
        };
        v
    }

    fn render_if_changed(&mut self) -> Result<(), VrError> {
        let view = self.compose_view();
        if self.last_view.as_ref() == Some(&view) {
            return Ok(());
        }
        let image = self
            .renderer
            .render_keyboard(&self.layout, &view, &self.theme, &self.strings);
        upload(&mut self.backend, self.keyboard, &image)?;
        self.last_view = Some(view);
        Ok(())
    }

    fn apply_placement(&mut self, pose: Option<Pose>) -> Result<(), VrError> {
        let shape = (
            self.placement.width(&self.settings.placement),
            self.placement.curvature(&self.settings.placement),
        );
        if self.applied_shape != Some(shape) {
            self.backend.set_width(self.keyboard, shape.0)?;
            self.backend.set_curvature(self.keyboard, shape.1)?;
            self.applied_shape = Some(shape);
        }
        if let Some(p) = pose
            && self.applied_pose != Some(p)
        {
            self.backend.set_transform(self.keyboard, &p)?;
            self.applied_pose = Some(p);
        }
        Ok(())
    }

    fn candidates_hovered(&self) -> bool {
        self.lasers.iter().any(|l| {
            matches!(
                l.hover().or(l.locked()),
                Some(Target::Candidate(_) | Target::GridCell(_) | Target::More)
            )
        })
    }

    /// Runs one frame at time `now`.
    pub fn tick(&mut self, now: Instant) -> Result<TickOutcome, VrError> {
        let input = self.backend.poll()?;
        if input.quit_requested {
            return Ok(TickOutcome::Exit);
        }
        let dt = self
            .last_tick
            .map(|t| now.saturating_duration_since(t).as_secs_f32())
            .unwrap_or(1.0 / 90.0)
            .min(0.25);
        self.last_tick = Some(now);
        self.last_frame = input;

        // Dashboard open or headset in standby: release every press
        // without firing so no key sticks (design Section 3.3).
        let suspended = input.dashboard_visible || !input.headset_active;
        if suspended && !self.suspended {
            for l in &mut self.lasers {
                l.suspend();
            }
            self.placement.cancel_drag();
        }
        self.suspended = suspended;

        if self.visible {
            self.tick_keyboard(&input, now, dt)?;
        } else {
            self.tick_launcher(&input)?;
        }
        self.controller.poll(now, self.candidates_hovered());
        // An application opened or closed a field.
        for cmd in self.controller.take_commands() {
            self.run_command(cmd, &input)?;
        }
        if self.exit_requested {
            return Ok(TickOutcome::Exit);
        }
        if self.visible {
            self.render_if_changed()?;
        }
        for hand in Hand::ALL {
            let c = input.controller(hand);
            let i = hand.index();
            self.prev_grip[i] = suspended || !c.connected || c.grip;
            self.prev_trigger[i] = suspended
                || !c.connected
                || c.trigger >= self.settings.laser.press_threshold
                || (self.prev_trigger[i] && c.trigger > self.settings.laser.release_threshold);
        }
        Ok(TickOutcome::Continue)
    }

    fn tick_keyboard(&mut self, input: &FrameInput, now: Instant, dt: f32) -> Result<(), VrError> {
        let pose = self.placement.update(input, dt, &self.settings.placement);
        self.apply_placement(pose)?;
        let ctx = self
            .last_view
            .as_ref()
            .map(KeyboardView::hit_context)
            .unwrap_or_default();
        let eye = input.hmd.map(|h| h.position());
        let mut commands = Vec::new();
        for hand in Hand::ALL {
            let i = hand.index();
            let sample = *input.controller(hand);
            let tracked = sample.connected && !self.suspended;
            let ray = sample.aim.filter(|_| tracked).map(|a| self.aim_ray(&a));
            let dragging = self.placement.dragging() == Some(hand);
            let hit = if dragging {
                None
            } else {
                ray.and_then(|r| self.backend.intersect(self.keyboard, &r))
            };
            self.hits[i] = hit;
            let point = match hit {
                Some(h) => {
                    let raw = self.layout.uv_to_point(h.uv);
                    Some(if self.settings.laser.smoothing {
                        self.filters[i].filter(raw, now)
                    } else {
                        raw
                    })
                }
                None => {
                    self.filters[i].reset();
                    None
                }
            };
            if !sample.connected {
                self.lasers[i].suspend();
            } else if !self.suspended && !dragging {
                let layout = &self.layout;
                let controller = &self.controller;
                let events =
                    self.lasers[i].update(now, point, sample.trigger, layout, &ctx, |t| match t {
                        Target::Key(k) => layout
                            .keys
                            .get(k)
                            .is_some_and(|s| s.kind(trimasel_ui::Layer::Letters).repeats()),
                        // Paging and delay adjustments.
                        Target::PanelButton(_) | Target::MenuItem(_) => controller.repeats(t),
                        _ => false,
                    });
                for e in events {
                    match e {
                        LaserEvent::HoverEnter(_) => {
                            let h = &self.settings.haptics;
                            let (us, amp) = (h.hover_us, h.hover_amplitude);
                            self.haptic(hand, us, amp);
                        }
                        LaserEvent::Pressed(_) => {
                            let h = &self.settings.haptics;
                            let (us, amp) = (h.press_us, h.press_amplitude);
                            self.haptic(hand, us, amp);
                        }
                        LaserEvent::Activate(t) => {
                            if let Some(cmd) = self.controller.activate(&self.layout, t, now) {
                                commands.push(cmd);
                            }
                        }
                        LaserEvent::Cancelled(_) => {}
                        LaserEvent::PressedOutside => {
                            if ray.is_some() && self.settings.laser.dismiss_on_outside_click {
                                commands.push(AppCommand::Close);
                            }
                        }
                    }
                }
            }

            // Grip on the drag bar moves the keyboard.
            let grip_rise = sample.grip && !self.prev_grip[i];
            if grip_rise
                && !self.suspended
                && self.placement.dragging().is_none()
                && self.lasers[i].hover() == Some(Target::DragBar)
                && let Some(aim) = sample.aim
                && self.placement.begin_drag(hand, &aim)
            {
                self.lasers[i].suspend();
                self.haptic(
                    hand,
                    self.settings.haptics.press_us,
                    self.settings.haptics.press_amplitude,
                );
            }
            if dragging && (!sample.connected || sample.aim.is_none()) {
                self.placement.cancel_drag();
            } else if dragging && !sample.grip {
                self.placement.end_drag(input);
            }

            // Pointer and beam overlays.
            match hit {
                Some(h) => {
                    let p = facing(h.point + h.normal * POINTER_LIFT_M, h.normal);
                    self.backend.set_transform(self.pointers[i], &p)?;
                    self.backend.set_visible(self.pointers[i], true)?;
                }
                None => self.backend.set_visible(self.pointers[i], false)?,
            }
            match ray {
                Some(r) => {
                    let length = BEAM_WIDTH_M * BEAM_TEXTURE.1 as f32 / BEAM_TEXTURE.0 as f32;
                    self.backend
                        .set_transform(self.beams[i], &beam_pose(&r, length, eye))?;
                    self.backend.set_visible(self.beams[i], true)?;
                }
                None => self.backend.set_visible(self.beams[i], false)?,
            }
        }
        let changed = !commands.is_empty();
        for cmd in commands {
            self.run_command(cmd, input)?;
        }
        if changed && self.visible {
            // Apply a new mode or recenter in this frame, not the next.
            let pose = self.placement.pose();
            self.apply_placement(pose)?;
        }
        Ok(())
    }

    /// While the keyboard is closed, a small button rides on the anchor
    /// controller; pointing the other laser at it and pulling the trigger
    /// opens the keyboard again.
    fn tick_launcher(&mut self, input: &FrameInput) -> Result<(), VrError> {
        let anchor = self.placement.anchor();
        let a = input.controller(anchor);
        let Some(aim) = a.aim.filter(|_| a.connected && !self.suspended) else {
            self.backend.set_visible(self.launcher, false)?;
            return Ok(());
        };
        let mut offset = Pose::rotation_x(-0.9);
        offset.set_position(Vec3::new(0.0, 0.05, 0.06));
        self.backend
            .set_transform(self.launcher, &aim.then(&offset))?;
        self.backend.set_visible(self.launcher, true)?;
        let other = anchor.other();
        let o = *input.controller(other);
        let pressed = o.trigger >= self.settings.laser.press_threshold;
        if o.connected
            && pressed
            && !self.prev_trigger[other.index()]
            && let Some(oa) = o.aim
        {
            let ray = self.aim_ray(&oa);
            if self.backend.intersect(self.launcher, &ray).is_some() {
                self.haptic(
                    other,
                    self.settings.haptics.press_us,
                    self.settings.haptics.press_amplitude,
                );
                self.open()?;
            }
        }
        Ok(())
    }

    /// Runs until the runtime asks to exit.
    pub fn run(&mut self) -> Result<(), VrError> {
        loop {
            self.backend.wait_frame(Duration::from_millis(50));
            if self.tick(Instant::now())? == TickOutcome::Exit {
                return Ok(());
            }
        }
    }
}

fn upload<B: VrBackend>(backend: &mut B, id: OverlayId, image: &RgbaImage) -> Result<(), VrError> {
    backend.set_texture(
        id,
        &Texture {
            width: image.width,
            height: image.height,
            rgba: &image.data,
        },
    )
}
