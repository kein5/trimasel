//! `OpenVrBackend`: TRIMASEL's `VrBackend` over a runtime-loaded
//! `openvr_api` (Windows v1; the same code builds for Linux SteamVR).
//!
//! Input uses controller-state polling (`IVRSystem::GetControllerState`)
//! and device poses (`GetDeviceToAbsoluteTrackingPose`); see
//! `docs/m2-overlay.md` for why SteamVR Input action sets are deferred.

use std::collections::BTreeSet;
use std::ffi::{CStr, CString, c_void};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use libloading::Library;
use trimasel_vr::{
    ControllerSample, FrameInput, Hand, HapticPulse, Hit, OverlayId, OverlaySpec, Pose, Ray,
    Texture, Vec3, VrBackend, VrError, normalize_curvature,
};

use crate::ffi::{self, overlay as ov, system as sys};
use crate::locate;

/// `true` when OpenVR reports intersection UVs with `v = 0` at the bottom
/// of the image (OpenGL convention, as for overlay mouse events). Not
/// verified on hardware yet; `TRIMASEL_OPENVR_FLIP_V=0` turns the flip off
/// for an on-device check without rebuilding.
const UV_ORIGIN_BOTTOM_LEFT: bool = true;

struct SystemFns {
    get_time_since_last_vsync: ffi::GetTimeSinceLastVsync,
    get_poses: ffi::GetDeviceToAbsoluteTrackingPose,
    get_activity_level: ffi::GetTrackedDeviceActivityLevel,
    get_index_for_role: ffi::GetTrackedDeviceIndexForControllerRole,
    get_float_property: ffi::GetFloatTrackedDeviceProperty,
    poll_next_event: ffi::PollNextEvent,
    get_controller_state: ffi::GetControllerState,
    trigger_haptic_pulse: ffi::TriggerHapticPulse,
    acknowledge_quit_exiting: ffi::AcknowledgeQuitExiting,
}

struct OverlayFns {
    create: ffi::CreateOverlay,
    destroy: ffi::DestroyOverlay,
    error_name: ffi::GetOverlayErrorNameFromEnum,
    set_sort_order: ffi::SetOverlaySortOrder,
    set_width: ffi::SetOverlayF32,
    set_curvature: ffi::SetOverlayF32,
    set_transform_absolute: ffi::SetOverlayTransformAbsolute,
    show: ffi::OverlayOp,
    hide: ffi::OverlayOp,
    wait_frame_sync: ffi::WaitFrameSync,
    compute_intersection: ffi::ComputeOverlayIntersection,
    set_raw: ffi::SetOverlayRaw,
    is_dashboard_visible: ffi::IsDashboardVisible,
}

/// The OpenVR runtime connection.
pub struct OpenVrBackend {
    shutdown: ffi::VR_ShutdownInternal,
    system: SystemFns,
    overlay: OverlayFns,
    overlays: BTreeSet<u64>,
    poses: [ffi::TrackedDevicePose; ffi::MAX_TRACKED_DEVICE_COUNT],
    controller_index: [ffi::TrackedDeviceIndex; 2],
    frame_seconds: f32,
    vsync_to_photons: f32,
    flip_v: bool,
    quit: bool,
    library_path: PathBuf,
    // Dropped last: every function pointer above points into it.
    _library: Library,
}

impl std::fmt::Debug for OpenVrBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenVrBackend")
            .field("library", &self.library_path)
            .field("overlays", &self.overlays.len())
            .finish()
    }
}

fn prediction_seconds(frame_seconds: f32, since_vsync: f32, vsync_to_photons: f32) -> f32 {
    if !since_vsync.is_finite() || since_vsync < 0.0 {
        return 0.0;
    }
    (frame_seconds - since_vsync + vsync_to_photons).clamp(0.0, 0.1)
}

fn mat_to_pose(m: &ffi::HmdMatrix34) -> Pose {
    Pose { m: m.m }
}

fn pose_to_mat(p: &Pose) -> ffi::HmdMatrix34 {
    ffi::HmdMatrix34 { m: p.m }
}

fn intersection_hit(results: &ffi::IntersectionResults, flip_v: bool) -> Option<Hit> {
    let [u, v] = results.uvs.v;
    let v = if flip_v { 1.0 - v } else { v };
    if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
        return None;
    }
    let point = vec3(&results.point);
    let normal = vec3(&results.normal);
    let distance = results.distance;
    if !point.is_finite() || !normal.is_finite() || !distance.is_finite() || distance < 0.0 {
        return None;
    }
    Some(Hit {
        uv: [u, v],
        point,
        normal,
        distance,
    })
}

fn vec3(v: &ffi::HmdVector3) -> Vec3 {
    Vec3::new(v.v[0], v.v[1], v.v[2])
}

/// # Safety
/// `lib` must be OpenVR's client library and `T` the export's exact type.
unsafe fn symbol<T: Copy>(lib: &Library, name: &[u8]) -> Result<T, VrError> {
    // SAFETY: guaranteed by the caller.
    unsafe { lib.get::<T>(name) }.map(|s| *s).map_err(|e| {
        VrError::RuntimeUnavailable(format!(
            "{} lacks {}: {e}",
            locate::LIBRARY_NAME,
            String::from_utf8_lossy(name).trim_end_matches('\0')
        ))
    })
}

macro_rules! table_entry {
    ($table:expr, $index:expr, $what:literal) => {
        // SAFETY: `$table` came from VR_GetGenericInterface for an interface
        // version whose table has more than `$index` entries (ffi.rs), and
        // the target type matches the header declaration.
        unsafe { ffi::entry($table, $index) }
            .ok_or_else(|| VrError::Init(format!("OpenVR function {} is missing", $what)))?
    };
}

impl OpenVrBackend {
    /// Loads `openvr_api` from the default locations and starts an overlay
    /// application connection.
    pub fn connect() -> Result<Self, VrError> {
        let candidates = locate::default_candidates();
        let mut tried = Vec::new();
        for path in candidates {
            if !path.is_file() {
                tried.push(format!("{} (not found)", path.display()));
                continue;
            }
            return Self::connect_with(&path);
        }
        Err(VrError::RuntimeUnavailable(format!(
            "SteamVR's {} was not found. Install SteamVR from Steam and start it once. Tried: {}",
            locate::LIBRARY_NAME,
            if tried.is_empty() {
                "no locations".to_owned()
            } else {
                tried.join("; ")
            }
        )))
    }

    /// Loads the library at `path` and starts an overlay application.
    /// The library path must be absolute.
    pub fn connect_with(path: &Path) -> Result<Self, VrError> {
        if !path.is_absolute() {
            return Err(VrError::RuntimeUnavailable(
                "The OpenVR library path must be absolute.".to_owned(),
            ));
        }
        // SAFETY: loading OpenVR's client library runs its initializers,
        // which have no preconditions; the path is absolute.
        let library = unsafe { Library::new(path) }.map_err(|e| {
            VrError::RuntimeUnavailable(format!("cannot load {}: {e}", path.display()))
        })?;
        // SAFETY: the types match the exports in openvr_capi.h.
        let (shutdown, get_interface, describe) = unsafe {
            (
                symbol::<ffi::VR_ShutdownInternal>(&library, b"VR_ShutdownInternal\0")?,
                symbol::<ffi::VR_GetGenericInterface>(&library, b"VR_GetGenericInterface\0")?,
                symbol::<ffi::VR_GetVRInitErrorAsEnglishDescription>(
                    &library,
                    b"VR_GetVRInitErrorAsEnglishDescription\0",
                )
                .ok(),
            )
        };
        let describe_error = |code: i32| -> String {
            describe
                // SAFETY: the export returns a static C string or null.
                .map(|d| unsafe { d(code) })
                .filter(|p| !p.is_null())
                // SAFETY: non-null pointers from OpenVR are NUL-terminated.
                .map(|p| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
                .map(|s| {
                    if s.contains(&code.to_string()) {
                        s
                    } else {
                        format!("{s} (error {code})")
                    }
                })
                .unwrap_or_else(|| format!("error {code}"))
        };

        let mut error = 0i32;
        // SAFETY: VR_InitInternal2 accepts a valid error pointer, an
        // application type, and a null startup-info string.
        unsafe {
            if let Ok(init2) = symbol::<ffi::VR_InitInternal2>(&library, b"VR_InitInternal2\0") {
                init2(&mut error, ffi::APPLICATION_OVERLAY, std::ptr::null());
            } else {
                let init = symbol::<ffi::VR_InitInternal>(&library, b"VR_InitInternal\0")?;
                init(&mut error, ffi::APPLICATION_OVERLAY);
            }
        }
        if error != 0 {
            return Err(VrError::Init(describe_error(error)));
        }

        let table = |name: &str| -> Result<*const *const c_void, VrError> {
            let c = CString::new(name).expect("interface name has no NUL");
            let mut err = 0i32;
            // SAFETY: valid NUL-terminated name and error pointer.
            let p = unsafe { get_interface(c.as_ptr(), &mut err) };
            if p == 0 || err != 0 {
                Err(VrError::Init(format!(
                    "SteamVR does not offer {name}; update SteamVR ({})",
                    describe_error(err)
                )))
            } else {
                Ok(p as *const *const c_void)
            }
        };
        let fail = |e: VrError| {
            // SAFETY: init succeeded above, so shutdown is valid.
            unsafe { shutdown() };
            e
        };
        let sys_table = table(ffi::SYSTEM_INTERFACE).map_err(fail)?;
        let ov_table = table(ffi::OVERLAY_INTERFACE).map_err(fail)?;
        let resolve = || -> Result<(SystemFns, OverlayFns), VrError> {
            Ok((
                SystemFns {
                    get_time_since_last_vsync: table_entry!(
                        sys_table,
                        sys::GET_TIME_SINCE_LAST_VSYNC,
                        "GetTimeSinceLastVsync"
                    ),
                    get_poses: table_entry!(
                        sys_table,
                        sys::GET_DEVICE_TO_ABSOLUTE_TRACKING_POSE,
                        "GetDeviceToAbsoluteTrackingPose"
                    ),
                    get_activity_level: table_entry!(
                        sys_table,
                        sys::GET_TRACKED_DEVICE_ACTIVITY_LEVEL,
                        "GetTrackedDeviceActivityLevel"
                    ),
                    get_index_for_role: table_entry!(
                        sys_table,
                        sys::GET_TRACKED_DEVICE_INDEX_FOR_CONTROLLER_ROLE,
                        "GetTrackedDeviceIndexForControllerRole"
                    ),
                    get_float_property: table_entry!(
                        sys_table,
                        sys::GET_FLOAT_TRACKED_DEVICE_PROPERTY,
                        "GetFloatTrackedDeviceProperty"
                    ),
                    poll_next_event: table_entry!(sys_table, sys::POLL_NEXT_EVENT, "PollNextEvent"),
                    get_controller_state: table_entry!(
                        sys_table,
                        sys::GET_CONTROLLER_STATE,
                        "GetControllerState"
                    ),
                    trigger_haptic_pulse: table_entry!(
                        sys_table,
                        sys::TRIGGER_HAPTIC_PULSE,
                        "TriggerHapticPulse"
                    ),
                    acknowledge_quit_exiting: table_entry!(
                        sys_table,
                        sys::ACKNOWLEDGE_QUIT_EXITING,
                        "AcknowledgeQuit_Exiting"
                    ),
                },
                OverlayFns {
                    create: table_entry!(ov_table, ov::CREATE_OVERLAY, "CreateOverlay"),
                    destroy: table_entry!(ov_table, ov::DESTROY_OVERLAY, "DestroyOverlay"),
                    error_name: table_entry!(
                        ov_table,
                        ov::GET_OVERLAY_ERROR_NAME_FROM_ENUM,
                        "GetOverlayErrorNameFromEnum"
                    ),
                    set_sort_order: table_entry!(
                        ov_table,
                        ov::SET_OVERLAY_SORT_ORDER,
                        "SetOverlaySortOrder"
                    ),
                    set_width: table_entry!(
                        ov_table,
                        ov::SET_OVERLAY_WIDTH_IN_METERS,
                        "SetOverlayWidthInMeters"
                    ),
                    set_curvature: table_entry!(
                        ov_table,
                        ov::SET_OVERLAY_CURVATURE,
                        "SetOverlayCurvature"
                    ),
                    set_transform_absolute: table_entry!(
                        ov_table,
                        ov::SET_OVERLAY_TRANSFORM_ABSOLUTE,
                        "SetOverlayTransformAbsolute"
                    ),
                    show: table_entry!(ov_table, ov::SHOW_OVERLAY, "ShowOverlay"),
                    hide: table_entry!(ov_table, ov::HIDE_OVERLAY, "HideOverlay"),
                    wait_frame_sync: table_entry!(ov_table, ov::WAIT_FRAME_SYNC, "WaitFrameSync"),
                    compute_intersection: table_entry!(
                        ov_table,
                        ov::COMPUTE_OVERLAY_INTERSECTION,
                        "ComputeOverlayIntersection"
                    ),
                    set_raw: table_entry!(ov_table, ov::SET_OVERLAY_RAW, "SetOverlayRaw"),
                    is_dashboard_visible: table_entry!(
                        ov_table,
                        ov::IS_DASHBOARD_VISIBLE,
                        "IsDashboardVisible"
                    ),
                },
            ))
        };
        let (system, overlay) = resolve().map_err(fail)?;

        let flip_v = match std::env::var("TRIMASEL_OPENVR_FLIP_V").as_deref() {
            Ok("0") => false,
            Ok("1") => true,
            _ => UV_ORIGIN_BOTTOM_LEFT,
        };
        let mut backend = Self {
            shutdown,
            system,
            overlay,
            overlays: BTreeSet::new(),
            poses: [ffi::TrackedDevicePose::default(); ffi::MAX_TRACKED_DEVICE_COUNT],
            controller_index: [ffi::TRACKED_DEVICE_INDEX_INVALID; 2],
            frame_seconds: 1.0 / 90.0,
            vsync_to_photons: 0.0,
            flip_v,
            quit: false,
            library_path: path.to_path_buf(),
            _library: library,
        };
        backend.read_display_timing();
        Ok(backend)
    }

    /// Path of the loaded `openvr_api`.
    pub fn library_path(&self) -> &Path {
        &self.library_path
    }

    fn float_property(&self, device: ffi::TrackedDeviceIndex, prop: i32) -> Option<f32> {
        let mut err = 0i32;
        // SAFETY: valid device index type, property id, and error pointer.
        let v = unsafe { (self.system.get_float_property)(device, prop, &mut err) };
        (err == 0 && v.is_finite()).then_some(v)
    }

    fn read_display_timing(&mut self) {
        let hmd = ffi::TRACKED_DEVICE_INDEX_HMD;
        if let Some(hz) = self
            .float_property(hmd, ffi::PROP_DISPLAY_FREQUENCY_FLOAT)
            .filter(|hz| *hz > 1.0)
        {
            self.frame_seconds = 1.0 / hz;
        }
        if let Some(s) = self.float_property(hmd, ffi::PROP_SECONDS_FROM_VSYNC_TO_PHOTONS_FLOAT) {
            self.vsync_to_photons = s.clamp(0.0, 0.1);
        }
    }

    /// Seconds from now until the next frame's photons, for pose
    /// prediction.
    fn predicted_seconds(&self) -> f32 {
        let mut since = 0.0f32;
        let mut frame = 0u64;
        // SAFETY: valid out pointers.
        let ok = unsafe { (self.system.get_time_since_last_vsync)(&mut since, &mut frame) };
        if !ok {
            return 0.0;
        }
        prediction_seconds(self.frame_seconds, since, self.vsync_to_photons)
    }

    fn overlay_error(&self, code: i32, what: &str) -> VrError {
        // SAFETY: returns a static C string or null.
        let name = unsafe { (self.overlay.error_name)(code) };
        let name = if name.is_null() {
            format!("error {code}")
        } else {
            // SAFETY: non-null pointers from OpenVR are NUL-terminated.
            unsafe { CStr::from_ptr(name) }
                .to_string_lossy()
                .into_owned()
        };
        VrError::Overlay(format!("{what}: {name}"))
    }

    fn check(&self, code: i32, what: &str) -> Result<(), VrError> {
        if code == ffi::OVERLAY_ERROR_NONE {
            Ok(())
        } else {
            Err(self.overlay_error(code, what))
        }
    }

    fn handle(&self, id: OverlayId) -> Result<u64, VrError> {
        if self.overlays.contains(&id.0) {
            Ok(id.0)
        } else {
            Err(VrError::Overlay(format!("unknown overlay {}", id.0)))
        }
    }

    fn controller(&mut self, hand: Hand) -> ControllerSample {
        let role = match hand {
            Hand::Left => ffi::ROLE_LEFT_HAND,
            Hand::Right => ffi::ROLE_RIGHT_HAND,
        };
        // SAFETY: plain value call.
        let index = unsafe { (self.system.get_index_for_role)(role) };
        self.controller_index[hand.index()] = index;
        if index == ffi::TRACKED_DEVICE_INDEX_INVALID
            || index as usize >= ffi::MAX_TRACKED_DEVICE_COUNT
        {
            return ControllerSample::default();
        }
        let pose = self.poses[index as usize];
        let mut state = ffi::ControllerState::default();
        // SAFETY: valid out pointer and the struct's exact size.
        let ok = unsafe {
            (self.system.get_controller_state)(
                index,
                &mut state,
                size_of::<ffi::ControllerState>() as u32,
            )
        };
        Self::controller_sample(pose, ok.then_some(state))
    }

    fn controller_sample(
        pose: ffi::TrackedDevicePose,
        state: Option<ffi::ControllerState>,
    ) -> ControllerSample {
        let Some(state) = state else {
            return ControllerSample::default();
        };
        // Copy out of a possibly packed struct before use.
        let pressed = state.button_pressed;
        let axis = state.axis;
        let bit = |b: u32| pressed & (1u64 << b) != 0;
        let analog = axis[ffi::TRIGGER_AXIS].x;
        let Some(trigger) = trigger_pull(analog, bit(ffi::BUTTON_TRIGGER)) else {
            return ControllerSample::default();
        };
        ControllerSample {
            connected: pose.device_is_connected,
            aim: (pose.pose_is_valid && pose.device_is_connected)
                .then(|| mat_to_pose(&pose.device_to_absolute_tracking))
                .filter(Pose::is_finite),
            trigger,
            grip: bit(ffi::BUTTON_GRIP),
        }
    }
}

fn trigger_pull(analog: f32, pressed: bool) -> Option<f32> {
    if pressed {
        Some(1.0)
    } else {
        analog.is_finite().then(|| analog.clamp(0.0, 1.0))
    }
}

#[test]
fn invalid_trigger_axis_does_not_report_a_release() {
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(trigger_pull(invalid, false), None);
        assert_eq!(trigger_pull(invalid, true), Some(1.0));
    }
    assert_eq!(trigger_pull(0.0, false), Some(0.0));
    assert_eq!(trigger_pull(0.5, false), Some(0.5));
    assert_eq!(trigger_pull(1.2, false), Some(1.0));
}

impl VrBackend for OpenVrBackend {
    fn runtime_name(&self) -> &str {
        "OpenVR"
    }

    fn create_overlay(&mut self, spec: &OverlaySpec) -> Result<OverlayId, VrError> {
        OverlaySpec::validate_width(spec.width_m)?;
        let key = CString::new(spec.key.as_str())
            .map_err(|_| VrError::Overlay("overlay key contains NUL".into()))?;
        let name = CString::new(spec.name.as_str())
            .map_err(|_| VrError::Overlay("overlay name contains NUL".into()))?;
        let mut handle = 0u64;
        // SAFETY: valid C strings and out pointer.
        let code = unsafe { (self.overlay.create)(key.as_ptr(), name.as_ptr(), &mut handle) };
        self.check(code, "CreateOverlay")?;
        self.overlays.insert(handle);
        let id = OverlayId(handle);
        // SAFETY: `handle` was just created.
        let code = unsafe { (self.overlay.set_sort_order)(handle, spec.sort_order) };
        self.check(code, "SetOverlaySortOrder")?;
        self.set_width(id, spec.width_m)?;
        Ok(id)
    }

    fn destroy_overlay(&mut self, id: OverlayId) {
        if self.overlays.remove(&id.0) {
            // SAFETY: the handle belongs to this connection.
            unsafe { (self.overlay.destroy)(id.0) };
        }
    }

    fn set_texture(&mut self, id: OverlayId, texture: &Texture<'_>) -> Result<(), VrError> {
        let h = self.handle(id)?;
        texture.validate()?;
        // SAFETY: the buffer holds width * height * 4 bytes and OpenVR
        // copies it before returning; it does not write through the
        // pointer despite the non-const parameter.
        let code = unsafe {
            (self.overlay.set_raw)(
                h,
                texture.rgba.as_ptr() as *mut c_void,
                texture.width,
                texture.height,
                4,
            )
        };
        self.check(code, "SetOverlayRaw")
    }

    fn set_width(&mut self, id: OverlayId, width_m: f32) -> Result<(), VrError> {
        let h = self.handle(id)?;
        OverlaySpec::validate_width(width_m)?;
        // SAFETY: valid handle.
        let code = unsafe { (self.overlay.set_width)(h, width_m) };
        self.check(code, "SetOverlayWidthInMeters")
    }

    fn set_curvature(&mut self, id: OverlayId, curvature: f32) -> Result<(), VrError> {
        let h = self.handle(id)?;
        let curvature = normalize_curvature(curvature)?;
        // SAFETY: valid handle.
        let code = unsafe { (self.overlay.set_curvature)(h, curvature) };
        self.check(code, "SetOverlayCurvature")
    }

    fn set_transform(&mut self, id: OverlayId, pose: &Pose) -> Result<(), VrError> {
        let h = self.handle(id)?;
        if !pose.is_finite() {
            return Err(VrError::Overlay("overlay pose must be finite".into()));
        }
        let m = pose_to_mat(pose);
        // SAFETY: valid handle and matrix pointer.
        let code = unsafe {
            (self.overlay.set_transform_absolute)(h, ffi::TRACKING_UNIVERSE_STANDING, &m)
        };
        self.check(code, "SetOverlayTransformAbsolute")
    }

    fn set_visible(&mut self, id: OverlayId, visible: bool) -> Result<(), VrError> {
        let h = self.handle(id)?;
        // SAFETY: valid handle.
        let code = unsafe {
            if visible {
                (self.overlay.show)(h)
            } else {
                (self.overlay.hide)(h)
            }
        };
        self.check(
            code,
            if visible {
                "ShowOverlay"
            } else {
                "HideOverlay"
            },
        )
    }

    fn poll(&mut self) -> Result<FrameInput, VrError> {
        let mut event = ffi::VrEvent::default();
        // SAFETY: valid out pointer and the struct's exact size.
        while unsafe { (self.system.poll_next_event)(&mut event, size_of::<ffi::VrEvent>() as u32) }
        {
            let kind = event.event_type;
            if kind == ffi::EVENT_QUIT && !self.quit {
                self.quit = true;
                // SAFETY: no arguments; tells SteamVR this process exits.
                unsafe { (self.system.acknowledge_quit_exiting)() };
            }
        }
        let predicted = self.predicted_seconds();
        // SAFETY: the array holds MAX_TRACKED_DEVICE_COUNT poses.
        unsafe {
            (self.system.get_poses)(
                ffi::TRACKING_UNIVERSE_STANDING,
                predicted,
                self.poses.as_mut_ptr(),
                ffi::MAX_TRACKED_DEVICE_COUNT as u32,
            );
        }
        let hmd_pose = self.poses[ffi::TRACKED_DEVICE_INDEX_HMD as usize];
        let hmd = (hmd_pose.pose_is_valid && hmd_pose.device_is_connected)
            .then(|| mat_to_pose(&hmd_pose.device_to_absolute_tracking))
            .filter(Pose::is_finite);
        // SAFETY: plain value call.
        let activity = unsafe { (self.system.get_activity_level)(ffi::TRACKED_DEVICE_INDEX_HMD) };
        // SAFETY: no arguments.
        let dashboard_visible = unsafe { (self.overlay.is_dashboard_visible)() };
        let controllers = [self.controller(Hand::Left), self.controller(Hand::Right)];
        Ok(FrameInput {
            hmd,
            headset_active: activity != ffi::ACTIVITY_STANDBY,
            dashboard_visible,
            controllers,
            quit_requested: self.quit,
        })
    }

    fn intersect(&mut self, id: OverlayId, ray: &Ray) -> Option<Hit> {
        let h = self.handle(id).ok()?;
        let mut params = ffi::IntersectionParams {
            source: ffi::HmdVector3 {
                v: [ray.origin.x, ray.origin.y, ray.origin.z],
            },
            direction: ffi::HmdVector3 {
                v: [ray.direction.x, ray.direction.y, ray.direction.z],
            },
            origin: ffi::TRACKING_UNIVERSE_STANDING,
        };
        let mut results = ffi::IntersectionResults::default();
        // SAFETY: valid handle and pointers to initialized structs.
        let hit = unsafe { (self.overlay.compute_intersection)(h, &mut params, &mut results) };
        if !hit {
            return None;
        }
        intersection_hit(&results, self.flip_v)
    }

    fn haptic(&mut self, hand: Hand, pulse: HapticPulse) {
        let index = self.controller_index[hand.index()];
        if index == ffi::TRACKED_DEVICE_INDEX_INVALID {
            return;
        }
        // Legacy pulses take a duration only (at most 3999 us).
        let us = pulse.duration.as_micros().min(3999) as u16;
        if us > 0 {
            // SAFETY: plain value call.
            unsafe { (self.system.trigger_haptic_pulse)(index, 0, us) };
        }
    }

    fn wait_frame(&mut self, timeout: Duration) {
        let start = Instant::now();
        let ms = frame_wait_ms(timeout);
        if ms == 0 {
            return;
        }
        // SAFETY: plain value call.
        let code = unsafe { (self.overlay.wait_frame_sync)(ms) };
        if code != ffi::OVERLAY_ERROR_NONE {
            let delay = fallback_delay(
                Duration::from_secs_f32(self.frame_seconds),
                timeout,
                start.elapsed(),
            );
            if !delay.is_zero() {
                std::thread::sleep(delay);
            }
        }
    }
}

fn frame_wait_ms(timeout: Duration) -> u32 {
    timeout.as_millis().min(1000) as u32
}

fn fallback_delay(frame: Duration, timeout: Duration, elapsed: Duration) -> Duration {
    frame.min(timeout).saturating_sub(elapsed)
}

impl Drop for OpenVrBackend {
    fn drop(&mut self) {
        for h in std::mem::take(&mut self.overlays) {
            // SAFETY: handles belong to this connection.
            unsafe { (self.overlay.destroy)(h) };
        }
        // SAFETY: init succeeded in connect_with; called once.
        unsafe { (self.shutdown)() };
    }
}

#[test]
fn invalid_intersection_geometry_is_a_miss_even_with_valid_uvs() {
    let valid = ffi::IntersectionResults {
        point: ffi::HmdVector3 {
            v: [0.0, 0.0, -1.0],
        },
        normal: ffi::HmdVector3 { v: [0.0, 0.0, 1.0] },
        uvs: ffi::HmdVector2 { v: [0.25, 0.75] },
        distance: 1.0,
    };
    assert_eq!(intersection_hit(&valid, true).unwrap().uv, [0.25, 0.25]);
    assert_eq!(intersection_hit(&valid, false).unwrap().uv, [0.25, 0.75]);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut invalid = valid;
        invalid.point.v[1] = bad;
        assert!(intersection_hit(&invalid, false).is_none());
        let mut invalid = valid;
        invalid.normal.v[2] = bad;
        assert!(intersection_hit(&invalid, false).is_none());
        let mut invalid = valid;
        invalid.distance = bad;
        assert!(intersection_hit(&invalid, false).is_none());
    }
    let mut behind = valid;
    behind.distance = -1.0;
    assert!(intersection_hit(&behind, false).is_none());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_vsync_elapsed_time_disables_pose_prediction() {
        for since in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.01] {
            assert_eq!(prediction_seconds(0.01, since, 0.002), 0.0);
        }
        assert!((prediction_seconds(0.01, 0.004, 0.002) - 0.008).abs() < 1e-6);
        assert_eq!(prediction_seconds(0.01, 0.02, 0.002), 0.0);
        assert_eq!(prediction_seconds(0.01, 0.0, 0.1), 0.1);
    }

    #[test]
    fn relative_library_path_is_rejected_before_loading() {
        let err = OpenVrBackend::connect_with(Path::new("missing-test-dir/openvr_api.dll"))
            .expect_err("relative library path");
        assert!(
            matches!(err, VrError::RuntimeUnavailable(ref msg) if msg.contains("absolute")),
            "{err}"
        );
    }

    #[test]
    fn frame_wait_never_rounds_timeout_up() {
        assert_eq!(frame_wait_ms(Duration::ZERO), 0);
        assert_eq!(frame_wait_ms(Duration::from_micros(999)), 0);
        assert_eq!(frame_wait_ms(Duration::from_millis(50)), 50);
        assert_eq!(frame_wait_ms(Duration::MAX), 1000);
    }

    #[test]
    fn frame_wait_fallback_accounts_for_time_already_spent() {
        let ms = Duration::from_millis;
        assert_eq!(fallback_delay(ms(11), ms(50), ms(50)), Duration::ZERO);
        assert_eq!(fallback_delay(ms(11), ms(5), ms(6)), Duration::ZERO);
        assert_eq!(fallback_delay(ms(11), ms(5), ms(3)), ms(2));
        assert_eq!(fallback_delay(ms(11), ms(50), ms(3)), ms(8));
        assert_eq!(fallback_delay(ms(11), ms(50), Duration::ZERO), ms(11));
    }

    #[test]
    fn tracking_matrix_keeps_translation_and_forward_axis() {
        let matrix = ffi::HmdMatrix34 {
            m: [
                [0.0, 0.0, 1.0, 0.5],
                [0.0, 1.0, 0.0, 1.6],
                [-1.0, 0.0, 0.0, -2.0],
            ],
        };
        let pose = mat_to_pose(&matrix);
        assert_eq!(pose.position(), Vec3::new(0.5, 1.6, -2.0));
        assert_eq!(pose.forward(), Vec3::new(-1.0, 0.0, 0.0));
        assert_eq!(pose_to_mat(&pose).m, matrix.m);
    }

    #[test]
    fn tracking_loss_removes_aim_without_releasing_held_buttons() {
        let state = ffi::ControllerState {
            button_pressed: (1 << ffi::BUTTON_TRIGGER) | (1 << ffi::BUTTON_GRIP),
            ..Default::default()
        };
        let mut pose = ffi::TrackedDevicePose {
            device_is_connected: true,
            device_to_absolute_tracking: pose_to_mat(&Pose::IDENTITY),
            ..Default::default()
        };
        let held = ControllerSample {
            connected: true,
            aim: None,
            trigger: 1.0,
            grip: true,
        };
        assert_eq!(OpenVrBackend::controller_sample(pose, Some(state)), held);
        pose.pose_is_valid = true;
        pose.device_to_absolute_tracking.m[0][3] = f32::NAN;
        assert_eq!(OpenVrBackend::controller_sample(pose, Some(state)), held);

        pose.device_to_absolute_tracking = pose_to_mat(&Pose::IDENTITY);
        assert_eq!(
            OpenVrBackend::controller_sample(pose, Some(state)),
            ControllerSample {
                aim: Some(Pose::IDENTITY),
                ..held
            }
        );
    }

    #[test]
    fn failed_controller_read_is_not_a_trigger_release() {
        let pose = ffi::TrackedDevicePose {
            device_is_connected: true,
            pose_is_valid: true,
            device_to_absolute_tracking: pose_to_mat(&Pose::IDENTITY),
            ..Default::default()
        };
        let released =
            OpenVrBackend::controller_sample(pose, Some(ffi::ControllerState::default()));
        assert!(released.connected);
        assert_eq!(released.aim, Some(Pose::IDENTITY));
        assert_eq!(released.trigger, 0.0);
        assert_eq!(
            OpenVrBackend::controller_sample(pose, None),
            ControllerSample::default()
        );
    }
}
