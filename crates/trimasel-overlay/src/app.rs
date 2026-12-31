//! The overlay application loop, generic over [`VrBackend`].
//!
//! One `tick` per runtime frame: read input, place the keyboard, run both
//! lasers, send activated keys to the controller, re-render the canvas only
//! when what it shows changed, and move the small pointer and beam
//! overlays. The same code runs against OpenVR on Windows and against
//! [`trimasel_vr::MockVrBackend`] in tests.

use std::time::{Duration, Instant};

use trimasel_ui::{
    Color, KeyboardView, Layout, PlacementView, Renderer, RgbaImage, Strings, Target, Theme,
    beam_image, pointer_image,
};
use trimasel_vr::{
    FrameInput, Hand, HapticPulse, Hit, OverlayId, OverlaySpec, Pose, Ray, Texture, Vec3,
    VrBackend, VrError,
};

use crate::controller::{AppCommand, KeyboardController, RetryNotice};
use crate::laser::{LaserConfig, LaserEvent, LaserPoint, LaserPointer};
use crate::menu::Confirmation;
use crate::one_euro::{OneEuroParams, PointFilter};
use crate::placement::Placement;
use crate::settings::{PlacementMode, Settings, SettingsFile, UiLanguage};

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

/// Show at most one placement save warning per run. A pending warning
/// must not replace another panel, such as a data removal confirmation.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PlacementWarning {
    Ready,
    Pending,
    Shown,
}

/// The keyboard overlay application.
pub struct OverlayApp<B: VrBackend> {
    backend: B,
    layout: Layout,
    theme: Theme,
    strings: Strings,
    renderer: Renderer,
    settings: Settings,
    settings_file: Option<SettingsFile>,
    placement_warning: PlacementWarning,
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
        settings_file: Option<SettingsFile>,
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
            settings_file,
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
            prev_trigger: [true; 2],
            last_frame: FrameInput::default(),
            shown_for_remote: false,
            exit_requested: false,
            settings_error: None,
            placement_warning: PlacementWarning::Ready,
        };
        let launcher_image = app.launcher_image();
        upload(&mut app.backend, app.launcher, &launcher_image)?;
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
        self.controller.on_open();
        // Update the pose and texture before showing the overlay so it never
        // flashes its pre-close position, hover, menu, or previous context
        // (design Sections 3.2 and 5.4).
        let frame = self.last_frame;
        self.placement.on_open(&frame, &self.settings.placement);
        for l in &mut self.lasers {
            // A trigger still held from the launcher click must not press
            // the key under it.
            l.suspend();
        }
        let pose = self.placement.pose();
        self.apply_placement(pose)?;
        self.render_if_changed()?;
        self.backend.set_visible(self.launcher, false)?;
        self.backend.set_visible(self.keyboard, true)?;
        self.visible = true;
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
        self.prev_trigger = [true; 2];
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
        if let Some(file) = &mut self.settings_file {
            self.settings_error = file.save(&self.settings).err().map(|e| e.to_string());
            // Each save writes the whole file, including the placement.
            if self.settings_error.is_none() && self.placement_warning == PlacementWarning::Pending
            {
                self.placement_warning = PlacementWarning::Ready;
            }
        }
    }

    fn run_command(&mut self, cmd: AppCommand, input: &FrameInput) -> Result<(), VrError> {
        match cmd {
            AppCommand::Close => {
                self.close()?;
                self.place_launcher(input)?;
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
                if self.settings_error.is_some()
                    && self.placement_warning == PlacementWarning::Ready
                {
                    self.placement_warning = PlacementWarning::Pending;
                }
            }
            AppCommand::Show => {
                if !self.visible {
                    self.open()?;
                    self.shown_for_remote = true;
                }
            }
            AppCommand::Hide => {
                // A replacement field may already be open in the same frame.
                if self.shown_for_remote && self.controller.remote_field().is_none() {
                    self.close()?;
                    self.place_launcher(input)?;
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
            if self.placement.held_by(hand) {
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

        let opening = self.controller.remote_field().map(|f| f.opening.clone());
        let notice = self.controller.retry_notice();
        let phrases = self.controller.phrase_screen();
        if self.visible {
            self.tick_keyboard(&input, now, dt, notice.as_ref())?;
        } else {
            self.tick_launcher(&input)?;
        }
        self.controller.poll(now, self.candidates_hovered());
        let field_changed = opening.as_ref() != self.controller.remote_field().map(|f| &f.opening);
        let notice_changed = notice != self.controller.retry_notice();
        let phrases_changed = phrases != self.controller.phrase_screen();
        for laser in &mut self.lasers {
            if let Some(target) = laser.locked()
                && (field_changed
                    || phrases_changed
                    || (notice_changed && matches!(target, Target::PanelButton(_)))
                    || self
                        .controller
                        .press_changed(target, self.last_view.as_ref()))
            {
                laser.suspend();
            }
        }
        // An application opened or closed a field.
        for cmd in self.controller.take_commands() {
            self.run_command(cmd, &input)?;
        }
        if self.exit_requested {
            return Ok(TickOutcome::Exit);
        }
        if self.visible {
            if !suspended
                && self.placement_warning == PlacementWarning::Pending
                && !self.controller.panel_open()
            {
                self.controller.menu.save_failed();
                self.placement_warning = PlacementWarning::Shown;
            }
            self.render_if_changed()?;
        }
        let anchor = input.controller(self.placement.anchor());
        let launcher_visible =
            !self.visible && !suspended && anchor.connected && anchor.aim.is_some();
        for hand in Hand::ALL {
            let c = input.controller(hand);
            let i = hand.index();
            // A neutral sample without a pose does not establish a release.
            let untracked = !c.connected || c.aim.is_none();
            self.prev_grip[i] = suspended || untracked || c.grip;
            self.prev_trigger[i] = !launcher_visible
                || untracked
                || !c.trigger.is_finite()
                || c.trigger >= self.settings.laser.press_threshold
                || (self.prev_trigger[i] && c.trigger > self.settings.laser.release_threshold);
        }
        Ok(TickOutcome::Continue)
    }

    fn tick_keyboard(
        &mut self,
        input: &FrameInput,
        now: Instant,
        dt: f32,
        notice: Option<&RetryNotice>,
    ) -> Result<(), VrError> {
        let pose = self.placement.update(input, dt, &self.settings.placement);
        self.apply_placement(pose)?;
        let ctx = self
            .last_view
            .as_ref()
            .map(KeyboardView::hit_context)
            .unwrap_or_default();
        let eye = input.hmd.map(|h| h.position());
        let mut commands = Vec::new();
        let confirmation = self.controller.confirmation();
        let mut notice_buttons = [None; 2];
        let choosing_phrase = self.controller.phrase_screen().is_some();
        let confirming_erasure = notice.is_none()
            && matches!(
                confirmation,
                Some(Confirmation::ClearLearning | Confirmation::RemoveData)
            );
        let mut choices = [None; 2];
        for hand in Hand::ALL {
            let i = hand.index();
            let sample = *input.controller(hand);
            let tracked = sample.connected && !self.suspended;
            let ray = sample.aim.filter(|_| tracked).map(|a| self.aim_ray(&a));
            let dragging = self.placement.held_by(hand);
            let hit = if dragging {
                None
            } else {
                ray.and_then(|r| self.backend.intersect(self.keyboard, &r))
            };
            self.hits[i] = hit;
            let point = match hit {
                Some(h) => {
                    let raw = self.layout.uv_to_point(h.uv);
                    let aim = if self.settings.laser.smoothing {
                        self.filters[i].filter(raw, now)
                    } else {
                        raw
                    };
                    Some(LaserPoint { raw, aim })
                }
                None => {
                    self.filters[i].reset();
                    None
                }
            };
            if !sample.connected || sample.aim.is_none() {
                self.lasers[i].suspend();
            } else if !self.suspended && !dragging {
                let layout = &self.layout;
                let controller = &self.controller;
                let events =
                    self.lasers[i].update_sample(now, point, sample.trigger, layout, &ctx, |t| {
                        match t {
                            Target::Key(k) => layout
                                .keys
                                .get(k)
                                .is_some_and(|s| s.kind(trimasel_ui::Layer::Letters).repeats()),
                            Target::KanaCell(i) => {
                                ctx.kana.and_then(|p| p.key(i)).is_some_and(|k| k.repeats())
                            }
                            // Paging and delay adjustments.
                            Target::PanelButton(_) | Target::MenuItem(_) => controller.repeats(t),
                            _ => false,
                        }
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
                        LaserEvent::Activate(t)
                            if choosing_phrase
                                || (confirming_erasure && matches!(t, Target::PanelButton(_))) =>
                        {
                            choices[i] = Some(t);
                        }
                        LaserEvent::Activate(Target::PanelButton(button)) if notice.is_some() => {
                            // Wait for both hands before sending or discarding any text.
                            notice_buttons[i] = Some(button);
                        }
                        LaserEvent::Activate(t) => {
                            if t == Target::PanelButton(0)
                                && confirmation != self.controller.confirmation()
                            {
                                continue;
                            }
                            // The other hand may have changed the notice or list earlier in this frame.
                            if matches!(t, Target::PanelButton(_))
                                && notice != self.controller.retry_notice().as_ref()
                            {
                                continue;
                            }
                            if self.controller.press_changed(t, self.last_view.as_ref()) {
                                continue;
                            }
                            if let Some(cmd) = self.controller.activate(&self.layout, t, now) {
                                commands.push(cmd);
                            }
                        }
                        LaserEvent::Cancelled(_) => {}
                        LaserEvent::PressedOutside => {
                            let blank_kana = ctx.kana.is_some()
                                && !ctx.panel_open
                                && !ctx.grid_open
                                && point.is_some_and(|p| self.layout.keys_area.contains(p.aim));
                            if !blank_kana
                                && ray.is_some()
                                && self.settings.laser.dismiss_on_outside_click
                            {
                                commands.push(AppCommand::Close);
                            }
                        }
                    }
                }
            }

            // Only a fresh grip on the bar may join an existing drag.
            let grip_rise = sample.grip && !self.prev_grip[i];
            if grip_rise
                && !self.suspended
                && self.lasers[i].hover() == Some(Target::DragBar)
                && self
                    .placement
                    .grip_bar(hand, input, &self.settings.placement)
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
        // Wait for both hands before acting on a phrase or erasing data.
        // Conflicting choices leave the question open. Identical choices fire once.
        let [left, right] = choices;
        if let Some(action) = left.or(right)
            && confirmation == self.controller.confirmation()
            && (left.is_none() || right.is_none() || left == right)
            && let Some(command) = self.controller.activate(&self.layout, action, now)
        {
            commands.push(command);
        }
        // The same button slot can change from Back to a destructive action.
        if confirmation != self.controller.confirmation() {
            for laser in &mut self.lasers {
                if laser.locked() == Some(Target::PanelButton(0)) {
                    laser.suspend();
                }
            }
        }
        // Opposite choices cancel each other. A second identical choice still
        // belongs to the original notice, never to a newly exposed menu.
        if !matches!(notice_buttons, [Some(0), Some(1)] | [Some(1), Some(0)]) {
            for button in notice_buttons.into_iter().flatten() {
                if notice != self.controller.retry_notice().as_ref() {
                    break;
                }
                self.controller
                    .activate(&self.layout, Target::PanelButton(button), now);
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

    /// Positions the launcher button on the anchor controller and shows it
    /// while the anchor is tracked and input is not suspended.
    fn place_launcher(&mut self, input: &FrameInput) -> Result<bool, VrError> {
        let anchor = self.placement.anchor();
        let a = input.controller(anchor);
        let Some(aim) = a.aim.filter(|_| a.connected && !self.suspended) else {
            self.backend.set_visible(self.launcher, false)?;
            return Ok(false);
        };
        let mut offset = Pose::rotation_x(-0.9);
        offset.set_position(Vec3::new(0.0, 0.05, 0.06));
        self.backend
            .set_transform(self.launcher, &aim.then(&offset))?;
        self.backend.set_visible(self.launcher, true)?;
        Ok(true)
    }

    /// While the keyboard is closed, a small button rides on the anchor
    /// controller; pointing the other laser at it and pulling the trigger
    /// opens the keyboard again.
    fn tick_launcher(&mut self, input: &FrameInput) -> Result<(), VrError> {
        if !self.place_launcher(input)? {
            return Ok(());
        }
        let other = self.placement.anchor().other();
        let o = *input.controller(other);
        let pressed = o.trigger.is_finite() && o.trigger >= self.settings.laser.press_threshold;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::{EngineHost, RecordingSink};
    use crate::placement::{default_hand_offset, default_head_offset, level_head};
    use trimasel_conversion::AsciiFallbackEngine;
    use trimasel_ui::NoFonts;
    use trimasel_vr::MockVrBackend;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum BackendOp {
        Texture(OverlayId),
        Transform(OverlayId, Pose),
        Visible(OverlayId, bool),
        Intersect(OverlayId),
    }

    struct OrderBackend {
        inner: MockVrBackend,
        ops: Vec<BackendOp>,
    }

    impl OrderBackend {
        fn new() -> Self {
            Self {
                inner: MockVrBackend::new(),
                ops: Vec::new(),
            }
        }
    }

    impl VrBackend for OrderBackend {
        fn runtime_name(&self) -> &str {
            self.inner.runtime_name()
        }
        fn create_overlay(&mut self, spec: &OverlaySpec) -> Result<OverlayId, VrError> {
            self.inner.create_overlay(spec)
        }
        fn destroy_overlay(&mut self, id: OverlayId) {
            self.inner.destroy_overlay(id);
        }
        fn set_texture(&mut self, id: OverlayId, texture: &Texture<'_>) -> Result<(), VrError> {
            self.ops.push(BackendOp::Texture(id));
            self.inner.set_texture(id, texture)
        }
        fn set_width(&mut self, id: OverlayId, width_m: f32) -> Result<(), VrError> {
            self.inner.set_width(id, width_m)
        }
        fn set_curvature(&mut self, id: OverlayId, curvature: f32) -> Result<(), VrError> {
            self.inner.set_curvature(id, curvature)
        }
        fn set_transform(&mut self, id: OverlayId, pose: &Pose) -> Result<(), VrError> {
            self.ops.push(BackendOp::Transform(id, *pose));
            self.inner.set_transform(id, pose)
        }
        fn set_visible(&mut self, id: OverlayId, visible: bool) -> Result<(), VrError> {
            self.ops.push(BackendOp::Visible(id, visible));
            self.inner.set_visible(id, visible)
        }
        fn poll(&mut self) -> Result<FrameInput, VrError> {
            self.inner.poll()
        }
        fn intersect(&mut self, id: OverlayId, ray: &Ray) -> Option<Hit> {
            self.ops.push(BackendOp::Intersect(id));
            self.inner.intersect(id, ray)
        }
        fn haptic(&mut self, hand: Hand, pulse: HapticPulse) {
            self.inner.haptic(hand, pulse);
        }
        fn wait_frame(&mut self, timeout: Duration) {
            self.inner.wait_frame(timeout);
        }
    }

    fn make_app(mode: PlacementMode) -> OverlayApp<OrderBackend> {
        let mut settings = Settings::default();
        settings.placement.mode = mode;
        let controller = KeyboardController::new(
            EngineHost::ready(Box::new(AsciiFallbackEngine::new())),
            Box::new(RecordingSink::new()),
        );
        OverlayApp::new(
            OrderBackend::new(),
            controller,
            Renderer::new(&NoFonts),
            settings,
            None,
        )
        .unwrap()
    }

    fn close_vec(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-3
    }

    fn close_pose(a: Pose, b: Pose) -> bool {
        close_vec(a.position(), b.position()) && close_vec(a.forward(), b.forward())
    }

    fn assert_transform_before_show(ops: &[BackendOp], kb: OverlayId, expected: Pose) {
        let show = ops
            .iter()
            .position(|op| matches!(op, BackendOp::Visible(id, true) if *id == kb))
            .expect("keyboard was shown");
        let last_transform = ops[..show].iter().rev().find_map(|op| match op {
            BackendOp::Transform(id, pose) if *id == kb => Some(*pose),
            _ => None,
        });
        assert!(
            last_transform.is_some_and(|pose| close_pose(pose, expected)),
            "last keyboard transform before show was {last_transform:?}, expected {expected:?}: {ops:?}"
        );
    }

    #[test]
    fn reopening_positions_the_keyboard_before_showing_it() {
        let mut now = Instant::now();
        let mut step = |app: &mut OverlayApp<OrderBackend>| {
            now += Duration::from_millis(16);
            app.tick(now).unwrap();
        };

        // Playspace mode: launcher click places the keyboard in front of the
        // new heading on the same frame, before showing it.
        let mut app = make_app(PlacementMode::Playspace);
        let kb = app.keyboard_overlay();
        let launcher = app.launcher_overlay();
        step(&mut app);
        app.close().unwrap();
        let turned = Pose::from_yaw(2.0, Vec3::new(0.4, 1.6, 0.3));
        app.backend_mut().inner.frame.hmd = Some(turned);
        step(&mut app);
        let lp = app.backend().inner.overlay(launcher).pose.unwrap();
        app.backend_mut().inner.frame.controllers[1].aim =
            Some(Pose::translation(lp.position() + lp.z_axis() * 0.3));
        assert!(
            app.backend_mut()
                .inner
                .aim_at(Hand::Right, launcher, [0.5, 0.5])
        );
        app.backend_mut().ops.clear();
        app.backend_mut().inner.set_trigger(Hand::Right, 1.0);
        step(&mut app);
        assert!(app.is_visible());
        let expected = level_head(&turned).then(&default_head_offset(&app.settings().placement));
        let shown_pose = app.backend().inner.overlay(kb).pose.unwrap();
        assert!(
            close_pose(shown_pose, expected),
            "playspace pose stale on reopen frame: got {shown_pose:?}, expected {expected:?}"
        );
        assert_transform_before_show(&app.backend().ops, kb, expected);

        // Head mode: reopening snaps to the new heading while keeping a custom
        // offset from a grip drag, and updates transform before showing.
        let mut app = make_app(PlacementMode::Head);
        let kb = app.keyboard_overlay();
        step(&mut app);
        let start_pose = app.placement().pose().unwrap();
        let grab_at = Pose::translation(Vec3::new(0.2, 1.1, -0.3));
        assert!(app.placement.begin_drag(Hand::Right, &grab_at));
        let moved_hand = Pose::translation(Vec3::new(0.2, 1.25, -0.3));
        app.backend_mut().inner.frame.controllers[1].aim = Some(moved_hand);
        app.backend_mut().inner.frame.controllers[1].grip = true;
        step(&mut app);
        let dragged = app.placement().pose().unwrap();
        assert!(dragged.position().y > start_pose.position().y + 0.1);
        let head0 = app.backend().inner.frame.hmd.unwrap();
        let custom_head_offset = level_head(&head0).inverse().then(&dragged);
        app.backend_mut().inner.frame.controllers[1].grip = false;
        step(&mut app);
        app.close().unwrap();

        let half_turn = Pose::from_yaw(std::f32::consts::PI, Vec3::new(-0.3, 1.6, 0.4));
        app.backend_mut().inner.frame.hmd = Some(half_turn);
        step(&mut app);
        app.backend_mut().ops.clear();
        let frame = app.last_frame;
        app.run_command(AppCommand::Show, &frame).unwrap();
        assert!(app.is_visible());
        let expected_head = level_head(&half_turn).then(&custom_head_offset);
        let shown_head = app.backend().inner.overlay(kb).pose.unwrap();
        assert!(
            close_pose(shown_head, expected_head),
            "head pose stale on reopen: got {shown_head:?}, expected {expected_head:?}"
        );
        assert_transform_before_show(&app.backend().ops, kb, expected_head);

        // Losing HMD tracking on reopen keeps the previous pose and custom offset.
        app.close().unwrap();
        app.backend_mut().inner.frame.hmd = None;
        step(&mut app);
        app.open().unwrap();
        assert!(close_pose(app.placement().pose().unwrap(), expected_head));
        assert!(close_pose(
            app.backend().inner.overlay(kb).pose.unwrap(),
            expected_head
        ));
        app.backend_mut().inner.frame.hmd = Some(half_turn);
        step(&mut app);
        assert!(
            close_pose(app.backend().inner.overlay(kb).pose.unwrap(), expected_head),
            "custom head offset must survive tracking recovery"
        );

        // Controller mode: reopening snaps to the anchor hand's current pose
        // while keeping a custom offset from a grip drag.
        let mut app = make_app(PlacementMode::Controller);
        let kb = app.keyboard_overlay();
        step(&mut app);
        let hand0 = app.backend().inner.frame.controllers[0].aim.unwrap();
        let default_ctrl = hand0.then(&default_hand_offset());
        assert!(close_pose(app.placement().pose().unwrap(), default_ctrl));
        let grab_at = Pose::translation(Vec3::new(0.2, 1.1, -0.3));
        assert!(app.placement.begin_drag(Hand::Right, &grab_at));
        app.backend_mut().inner.frame.controllers[1].aim =
            Some(Pose::translation(Vec3::new(0.2, 1.22, -0.3)));
        app.backend_mut().inner.frame.controllers[1].grip = true;
        step(&mut app);
        let dragged_ctrl = app.placement().pose().unwrap();
        let custom_hand_offset = hand0.inverse().then(&dragged_ctrl);
        app.backend_mut().inner.frame.controllers[1].grip = false;
        step(&mut app);
        app.close().unwrap();

        let hand1 = Pose::from_yaw(0.9, Vec3::new(0.5, 1.3, -0.4));
        app.backend_mut().inner.frame.controllers[0].aim = Some(hand1);
        step(&mut app);
        app.backend_mut().ops.clear();
        app.open().unwrap();
        let expected_ctrl = hand1.then(&custom_hand_offset);
        let shown_ctrl = app.backend().inner.overlay(kb).pose.unwrap();
        assert!(
            close_pose(shown_ctrl, expected_ctrl),
            "controller pose stale on reopen: got {shown_ctrl:?}, expected {expected_ctrl:?}"
        );
        assert_transform_before_show(&app.backend().ops, kb, expected_ctrl);

        // Disconnected anchor controller on reopen keeps the previous pose and
        // custom offset after reconnecting.
        app.close().unwrap();
        app.backend_mut().inner.frame.controllers[0].connected = false;
        step(&mut app);
        app.open().unwrap();
        assert!(close_pose(app.placement().pose().unwrap(), expected_ctrl));
        assert!(close_pose(
            app.backend().inner.overlay(kb).pose.unwrap(),
            expected_ctrl
        ));
        let hand2 = Pose::from_yaw(-0.5, Vec3::new(-0.2, 1.15, -0.25));
        app.backend_mut().inner.frame.controllers[0].connected = true;
        app.backend_mut().inner.frame.controllers[0].aim = Some(hand2);
        step(&mut app);
        assert!(
            close_pose(
                app.backend().inner.overlay(kb).pose.unwrap(),
                hand2.then(&custom_hand_offset)
            ),
            "custom hand offset must survive anchor reconnection"
        );
    }

    #[test]
    fn hide_command_does_not_reopen_on_a_simultaneous_trigger_pull() {
        let mut now = Instant::now();
        let mut step = |app: &mut OverlayApp<OrderBackend>| {
            now += Duration::from_millis(16);
            app.tick(now).unwrap();
        };
        let mut app = make_app(PlacementMode::Playspace);
        let launcher = app.launcher_overlay();
        step(&mut app);
        app.close().unwrap();
        step(&mut app);
        let lp = app.backend().inner.overlay(launcher).pose.unwrap();

        // Open for a remote field (`shown_for_remote = true`).
        let frame = app.last_frame;
        app.run_command(AppCommand::Show, &frame).unwrap();
        assert!(app.is_visible());
        assert!(app.shown_for_remote);

        // Aim the non-anchor hand at the launcher with trigger released.
        app.backend_mut().inner.frame.controllers[Hand::Right.index()].aim =
            Some(Pose::translation(lp.position() + lp.z_axis() * 0.3));
        assert!(
            app.backend_mut()
                .inner
                .aim_at(Hand::Right, launcher, [0.5, 0.5])
        );
        app.backend_mut().inner.set_trigger(Hand::Right, 0.0);
        step(&mut app);

        // On the frame the remote field closes, the other hand pulls its trigger.
        app.backend_mut().inner.haptics.clear();
        let mut close_frame = app.last_frame;
        close_frame.controllers[Hand::Right.index()].trigger = 1.0;
        app.run_command(AppCommand::Hide, &close_frame).unwrap();
        assert!(!app.is_visible());
        assert!(!app.shown_for_remote);
        assert!(app.backend().inner.overlay(launcher).visible);
        assert!(app.backend().inner.haptics.is_empty());

        // While the launcher is visible and armed, disconnecting the anchor on
        // the same frame as a pull hides the launcher without intersecting it.
        app.backend_mut().inner.set_trigger(Hand::Right, 0.0);
        step(&mut app);
        assert!(app.backend().inner.overlay(launcher).visible);
        app.backend_mut().ops.clear();
        app.backend_mut().inner.frame.controllers[Hand::Left.index()].connected = false;
        app.backend_mut().inner.set_trigger(Hand::Right, 1.0);
        step(&mut app);
        assert!(!app.is_visible());
        assert!(!app.backend().inner.overlay(launcher).visible);
        assert!(
            !app.backend().ops.contains(&BackendOp::Intersect(launcher)),
            "hidden launcher must not be intersected: {:?}",
            app.backend().ops
        );
    }

    fn assert_texture_before_show(ops: &[BackendOp], kb: OverlayId) {
        let show = ops
            .iter()
            .position(|op| matches!(op, BackendOp::Visible(id, true) if *id == kb))
            .expect("keyboard was shown");
        let before = ops[..show]
            .iter()
            .filter(|op| matches!(op, BackendOp::Texture(id) if *id == kb))
            .count();
        let after = ops[show + 1..]
            .iter()
            .filter(|op| matches!(op, BackendOp::Texture(id) if *id == kb))
            .count();
        assert_eq!(
            before, 1,
            "expected one keyboard texture upload before show: {ops:?}"
        );
        assert_eq!(
            after, 0,
            "unexpected keyboard texture upload after show: {ops:?}"
        );
    }

    #[test]
    fn reopening_uploads_fresh_texture_before_showing_keyboard() {
        use trimasel_conversion::{ConversionState, Preedit, PreeditSegment, SegmentStyle};
        use trimasel_platform::{IpcListener, TransportError};
        use trimasel_protocol::local::LocalStream;
        use trimasel_protocol::message::FieldHint;
        use trimasel_protocol::{HostEvent, ProtocolServer, ServerConfig, SessionInfo};

        #[derive(Debug)]
        struct ClosedListener;
        impl IpcListener for ClosedListener {
            type Stream = LocalStream;
            fn endpoint(&self) -> &str {
                "closed"
            }
            fn accept(&self) -> Result<Self::Stream, TransportError> {
                Err(TransportError::Closed)
            }
            fn close(&self) {}
        }

        let t0 = Instant::now();
        let mut now = t0;
        let mut step = |app: &mut OverlayApp<OrderBackend>| {
            now += Duration::from_millis(16);
            app.tick(now).unwrap();
        };

        // Initial startup uploads the keyboard texture once before showing it.
        let mut app = make_app(PlacementMode::Playspace);
        let kb = app.keyboard_overlay();
        let launcher = app.launcher_overlay();
        assert_texture_before_show(&app.backend().ops, kb);

        // Launcher reopen after closing with the menu open and a hover active:
        // the cleared texture is uploaded before the overlay becomes visible.
        step(&mut app);
        let layout = app.layout().clone();
        app.controller_mut().activate(&layout, Target::Menu, t0);
        let close_uv = [
            layout.close.center().x / layout.width as f32,
            layout.close.center().y / layout.height as f32,
        ];
        assert!(app.backend_mut().inner.aim_at(Hand::Right, kb, close_uv));
        step(&mut app);
        assert!(app.shown_view().unwrap().panel.is_some());
        assert_eq!(app.shown_view().unwrap().hover[1], Some(Target::Close));
        app.close().unwrap();
        step(&mut app);

        let lp = app.backend().inner.overlay(launcher).pose.unwrap();
        app.backend_mut().inner.frame.controllers[1].aim =
            Some(Pose::translation(lp.position() + lp.z_axis() * 0.3));
        assert!(
            app.backend_mut()
                .inner
                .aim_at(Hand::Right, launcher, [0.5, 0.5])
        );
        app.backend_mut().ops.clear();
        app.backend_mut().inner.set_trigger(Hand::Right, 1.0);
        step(&mut app);
        app.backend_mut().inner.set_trigger(Hand::Right, 0.0);
        assert!(app.is_visible());
        assert!(app.shown_view().unwrap().panel.is_none());
        assert_eq!(app.shown_view().unwrap().hover, [None, None]);
        assert_texture_before_show(&app.backend().ops, kb);

        // Direct open() after closing with the menu open updates the texture
        // immediately, before any tick().
        app.controller_mut().activate(&layout, Target::Menu, t0);
        step(&mut app);
        assert!(app.shown_view().unwrap().panel.is_some());
        app.close().unwrap();
        app.backend_mut().ops.clear();
        app.open().unwrap();
        assert!(app.shown_view().unwrap().panel.is_none());
        assert_texture_before_show(&app.backend().ops, kb);

        // Reopening when nothing changed shows the overlay without uploading a
        // duplicate texture.
        step(&mut app);
        app.close().unwrap();
        app.backend_mut().ops.clear();
        app.open().unwrap();
        assert!(app.backend().ops.contains(&BackendOp::Visible(kb, true)));
        assert!(
            !app.backend().ops.contains(&BackendOp::Texture(kb)),
            "unchanged reopen should not re-upload texture: {:?}",
            app.backend().ops
        );

        // Remote open_keyboard for a password field while hidden uploads the
        // private, cleared-context texture before showing the keyboard.
        let server = ProtocolServer::new(
            AsciiFallbackEngine::new(),
            ServerConfig::default(),
            Instant::now(),
        );
        let (runtime, _server_events) =
            trimasel_protocol::ServerRuntime::start(ClosedListener, server);
        let (tx, rx) = std::sync::mpsc::channel();
        app.controller_mut().attach_host(runtime.host(), rx);
        app.controller_mut().set_context("previous chat");
        step(&mut app);
        assert_eq!(app.shown_view().unwrap().preview.context, "previous chat");
        app.close().unwrap();
        step(&mut app);

        tx.send(HostEvent::Opened(SessionInfo {
            session_id: "s-pw".into(),
            field_id: "password".into(),
            client_name: "astarot".into(),
            field_hint: FieldHint::Password,
            purpose: None,
            max_length: None,
            anchor_pose: None,
            preceding_text: "secret".into(),
            opening: Default::default(),
            retry_revision: Default::default(),
            undelivered: Vec::new(),
        }))
        .unwrap();
        app.backend_mut().ops.clear();
        step(&mut app);
        assert!(app.is_visible());
        assert!(app.shown_view().unwrap().private);
        assert_eq!(app.shown_view().unwrap().preview.context, "");
        assert_texture_before_show(&app.backend().ops, kb);

        // Reopening a remote field with a restored draft runs controller.on_open()
        // before rendering, so the draft-kept indicator is in the single upload.
        app.close().unwrap();
        step(&mut app);
        tx.send(HostEvent::Opened(SessionInfo {
            session_id: "s-draft".into(),
            field_id: "chat".into(),
            client_name: "astarot".into(),
            field_hint: FieldHint::Chat,
            purpose: None,
            max_length: None,
            anchor_pose: None,
            preceding_text: String::new(),
            opening: Default::default(),
            retry_revision: Default::default(),
            undelivered: Vec::new(),
        }))
        .unwrap();
        tx.send(HostEvent::State(ConversionState {
            preedit: Preedit {
                segments: vec![PreeditSegment {
                    text: "きょう".into(),
                    reading: None,
                    style: SegmentStyle::Underline,
                }],
                cursor: 3,
            },
            ..ConversionState::default()
        }))
        .unwrap();
        app.backend_mut().ops.clear();
        step(&mut app);
        assert!(app.is_visible());
        assert!(app.shown_view().unwrap().draft_kept);
        assert_texture_before_show(&app.backend().ops, kb);
        runtime.stop();
    }
}
