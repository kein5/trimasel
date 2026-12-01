//! The small part of OpenVR's flat C API that TRIMASEL uses.
//!
//! Struct layouts, enum values, interface versions, and function-table
//! positions follow `headers/openvr_capi.h` and `headers/openvr.h` of
//! ValveSoftware/openvr v2.15.6 (2026-03-27, commit `0924064`), which is
//! licensed under BSD-3-Clause, Copyright (c) 2015, Valve Corporation. No
//! header or binary from the SDK is included in this repository;
//! `openvr_api` is loaded from the installed SteamVR runtime.
//!
//! Function tables (`FnTable:<interface>`) are arrays of function pointers.
//! Only the entries listed here are read, by position, and every one is
//! checked for null before use.

#![allow(non_camel_case_types, dead_code)]

use std::ffi::{c_char, c_void};

pub const SYSTEM_INTERFACE: &str = "FnTable:IVRSystem_026";
pub const OVERLAY_INTERFACE: &str = "FnTable:IVROverlay_028";

/// Entries in `VR_IVRSystem_FnTable` (51 in IVRSystem_026).
pub const SYSTEM_TABLE_LEN: usize = 51;
pub mod system {
    pub const GET_TIME_SINCE_LAST_VSYNC: usize = 6;
    pub const GET_DEVICE_TO_ABSOLUTE_TRACKING_POSE: usize = 12;
    pub const GET_TRACKED_DEVICE_ACTIVITY_LEVEL: usize = 16;
    pub const GET_TRACKED_DEVICE_INDEX_FOR_CONTROLLER_ROLE: usize = 18;
    pub const GET_FLOAT_TRACKED_DEVICE_PROPERTY: usize = 23;
    pub const POLL_NEXT_EVENT: usize = 30;
    pub const GET_CONTROLLER_STATE: usize = 37;
    pub const TRIGGER_HAPTIC_PULSE: usize = 39;
    pub const ACKNOWLEDGE_QUIT_EXITING: usize = 47;
}

/// Entries in `VR_IVROverlay_FnTable` (82 in IVROverlay_028).
pub const OVERLAY_TABLE_LEN: usize = 82;
pub mod overlay {
    pub const CREATE_OVERLAY: usize = 1;
    pub const DESTROY_OVERLAY: usize = 3;
    pub const GET_OVERLAY_ERROR_NAME_FROM_ENUM: usize = 8;
    pub const SET_OVERLAY_SORT_ORDER: usize = 20;
    pub const SET_OVERLAY_WIDTH_IN_METERS: usize = 22;
    pub const SET_OVERLAY_CURVATURE: usize = 24;
    pub const SET_OVERLAY_TRANSFORM_ABSOLUTE: usize = 33;
    pub const SHOW_OVERLAY: usize = 43;
    pub const HIDE_OVERLAY: usize = 44;
    pub const WAIT_FRAME_SYNC: usize = 47;
    pub const COMPUTE_OVERLAY_INTERSECTION: usize = 53;
    pub const SET_OVERLAY_RAW: usize = 62;
    pub const IS_DASHBOARD_VISIBLE: usize = 68;
}

pub type VROverlayHandle = u64;
pub type TrackedDeviceIndex = u32;

pub const MAX_TRACKED_DEVICE_COUNT: usize = 64;
pub const TRACKED_DEVICE_INDEX_HMD: TrackedDeviceIndex = 0;
pub const TRACKED_DEVICE_INDEX_INVALID: TrackedDeviceIndex = 0xFFFF_FFFF;

/// `EVRApplicationType::VRApplication_Overlay`.
pub const APPLICATION_OVERLAY: i32 = 2;
/// `ETrackingUniverseOrigin::TrackingUniverseStanding`.
pub const TRACKING_UNIVERSE_STANDING: i32 = 1;
/// `ETrackedControllerRole`.
pub const ROLE_LEFT_HAND: i32 = 1;
pub const ROLE_RIGHT_HAND: i32 = 2;
/// `EDeviceActivityLevel::k_EDeviceActivityLevel_Standby`.
pub const ACTIVITY_STANDBY: i32 = 3;
/// `EVRButtonId`.
pub const BUTTON_GRIP: u32 = 2;
pub const BUTTON_TRIGGER: u32 = 33;
/// `rAxis` index of the trigger (`k_EButton_Axis1`).
pub const TRIGGER_AXIS: usize = 1;
/// `ETrackedDeviceProperty`.
pub const PROP_SECONDS_FROM_VSYNC_TO_PHOTONS_FLOAT: i32 = 2001;
pub const PROP_DISPLAY_FREQUENCY_FLOAT: i32 = 2002;
/// `EVREventType::VREvent_Quit`.
pub const EVENT_QUIT: u32 = 700;
/// `EVROverlayError::VROverlayError_None`.
pub const OVERLAY_ERROR_NONE: i32 = 0;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HmdMatrix34 {
    pub m: [[f32; 4]; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HmdVector3 {
    pub v: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HmdVector2 {
    pub v: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrackedDevicePose {
    pub device_to_absolute_tracking: HmdMatrix34,
    pub velocity: HmdVector3,
    pub angular_velocity: HmdVector3,
    pub tracking_result: i32,
    pub pose_is_valid: bool,
    pub device_is_connected: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ControllerAxis {
    pub x: f32,
    pub y: f32,
}

/// `VRControllerState_t`. Packed to 4 bytes on Linux and macOS, as in
/// `openvr.h` ("originally defined mis-packed on Linux").
#[cfg_attr(windows, repr(C))]
#[cfg_attr(not(windows), repr(C, packed(4)))]
#[derive(Clone, Copy, Debug, Default)]
pub struct ControllerState {
    pub packet_num: u32,
    pub button_pressed: u64,
    pub button_touched: u64,
    pub axis: [ControllerAxis; 5],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct IntersectionParams {
    pub source: HmdVector3,
    pub direction: HmdVector3,
    pub origin: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct IntersectionResults {
    pub point: HmdVector3,
    pub normal: HmdVector3,
    pub uvs: HmdVector2,
    pub distance: f32,
}

/// `VREvent_t` with its 48-byte data union kept opaque. Packed to 4 bytes
/// on Linux and macOS, as in `openvr.h`.
#[cfg_attr(windows, repr(C))]
#[cfg_attr(not(windows), repr(C, packed(4)))]
#[derive(Clone, Copy, Debug, Default)]
pub struct VrEvent {
    pub event_type: u32,
    pub tracked_device_index: u32,
    pub event_age_seconds: f32,
    pub data: [u64; 6],
}

// Layouts measured from the v2.15.6 headers with clang for both targets
// (x86_64-pc-windows-msvc and x86_64-unknown-linux-gnu).
const _: () = assert!(size_of::<TrackedDevicePose>() == 80);
const _: () = assert!(size_of::<IntersectionParams>() == 28);
const _: () = assert!(size_of::<IntersectionResults>() == 36);
#[cfg(windows)]
const _: () = assert!(size_of::<ControllerState>() == 64 && size_of::<VrEvent>() == 64);
#[cfg(not(windows))]
const _: () = assert!(size_of::<ControllerState>() == 60 && size_of::<VrEvent>() == 60);

// Exported loader functions (`S_API`, C calling convention).
pub type VR_InitInternal2 =
    unsafe extern "C" fn(error: *mut i32, app_type: i32, startup_info: *const c_char) -> isize;
pub type VR_InitInternal = unsafe extern "C" fn(error: *mut i32, app_type: i32) -> isize;
pub type VR_ShutdownInternal = unsafe extern "C" fn();
pub type VR_GetGenericInterface =
    unsafe extern "C" fn(version: *const c_char, error: *mut i32) -> isize;
pub type VR_IsRuntimeInstalled = unsafe extern "C" fn() -> bool;
pub type VR_GetVRInitErrorAsEnglishDescription = unsafe extern "C" fn(error: i32) -> *const c_char;

// Function-table entries (`OPENVR_FNTABLE_CALLTYPE`: `__stdcall` on
// Windows, the platform C convention elsewhere; `extern "system"` maps to
// both).
pub type GetTimeSinceLastVsync =
    unsafe extern "system" fn(seconds: *mut f32, frame_counter: *mut u64) -> bool;
pub type GetDeviceToAbsoluteTrackingPose = unsafe extern "system" fn(
    origin: i32,
    predicted_seconds: f32,
    poses: *mut TrackedDevicePose,
    count: u32,
);
pub type GetTrackedDeviceActivityLevel =
    unsafe extern "system" fn(device: TrackedDeviceIndex) -> i32;
pub type GetTrackedDeviceIndexForControllerRole =
    unsafe extern "system" fn(role: i32) -> TrackedDeviceIndex;
pub type GetFloatTrackedDeviceProperty =
    unsafe extern "system" fn(device: TrackedDeviceIndex, prop: i32, error: *mut i32) -> f32;
pub type PollNextEvent = unsafe extern "system" fn(event: *mut VrEvent, size: u32) -> bool;
pub type GetControllerState = unsafe extern "system" fn(
    device: TrackedDeviceIndex,
    state: *mut ControllerState,
    size: u32,
) -> bool;
pub type TriggerHapticPulse =
    unsafe extern "system" fn(device: TrackedDeviceIndex, axis: u32, duration_us: u16);
pub type AcknowledgeQuitExiting = unsafe extern "system" fn();

pub type CreateOverlay = unsafe extern "system" fn(
    key: *const c_char,
    name: *const c_char,
    handle: *mut VROverlayHandle,
) -> i32;
pub type DestroyOverlay = unsafe extern "system" fn(handle: VROverlayHandle) -> i32;
pub type GetOverlayErrorNameFromEnum = unsafe extern "system" fn(error: i32) -> *const c_char;
pub type SetOverlaySortOrder =
    unsafe extern "system" fn(handle: VROverlayHandle, order: u32) -> i32;
pub type SetOverlayF32 = unsafe extern "system" fn(handle: VROverlayHandle, value: f32) -> i32;
pub type SetOverlayTransformAbsolute = unsafe extern "system" fn(
    handle: VROverlayHandle,
    origin: i32,
    transform: *const HmdMatrix34,
) -> i32;
pub type OverlayOp = unsafe extern "system" fn(handle: VROverlayHandle) -> i32;
pub type WaitFrameSync = unsafe extern "system" fn(timeout_ms: u32) -> i32;
pub type ComputeOverlayIntersection = unsafe extern "system" fn(
    handle: VROverlayHandle,
    params: *mut IntersectionParams,
    results: *mut IntersectionResults,
) -> bool;
pub type SetOverlayRaw = unsafe extern "system" fn(
    handle: VROverlayHandle,
    buffer: *mut c_void,
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
) -> i32;
pub type IsDashboardVisible = unsafe extern "system" fn() -> bool;

/// Reads entry `index` of a function table as `F`.
///
/// # Safety
/// `table` must point to a live function table with more than `index`
/// entries, and `F` must be the entry's exact function-pointer type.
pub unsafe fn entry<F: Copy>(table: *const *const c_void, index: usize) -> Option<F> {
    assert_eq!(size_of::<F>(), size_of::<*const c_void>());
    // SAFETY: the caller guarantees `table` has more than `index` entries.
    let p = unsafe { *table.add(index) };
    if p.is_null() {
        None
    } else {
        // SAFETY: `F` is a function-pointer type of the same size, and the
        // caller guarantees it matches the entry's signature.
        Some(unsafe { std::mem::transmute_copy::<*const c_void, F>(&p) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_positions_are_inside_the_tables() {
        for i in [
            system::GET_TIME_SINCE_LAST_VSYNC,
            system::GET_DEVICE_TO_ABSOLUTE_TRACKING_POSE,
            system::GET_TRACKED_DEVICE_ACTIVITY_LEVEL,
            system::GET_TRACKED_DEVICE_INDEX_FOR_CONTROLLER_ROLE,
            system::GET_FLOAT_TRACKED_DEVICE_PROPERTY,
            system::POLL_NEXT_EVENT,
            system::GET_CONTROLLER_STATE,
            system::TRIGGER_HAPTIC_PULSE,
            system::ACKNOWLEDGE_QUIT_EXITING,
        ] {
            assert!(i < SYSTEM_TABLE_LEN);
        }
        for i in [
            overlay::CREATE_OVERLAY,
            overlay::DESTROY_OVERLAY,
            overlay::SET_OVERLAY_RAW,
            overlay::IS_DASHBOARD_VISIBLE,
            overlay::COMPUTE_OVERLAY_INTERSECTION,
        ] {
            assert!(i < OVERLAY_TABLE_LEN);
        }
    }

    #[test]
    fn entry_reads_typed_pointers_and_rejects_null() {
        unsafe extern "system" fn answer() -> i32 {
            42
        }
        let table: [*const c_void; 2] = [std::ptr::null(), answer as *const c_void];
        // SAFETY: the table has two entries and entry 1 is `answer`.
        let f: Option<unsafe extern "system" fn() -> i32> = unsafe { entry(table.as_ptr(), 1) };
        // SAFETY: `answer` has no preconditions.
        assert_eq!(unsafe { f.unwrap()() }, 42);
        // SAFETY: entry 0 exists and is null.
        let none: Option<unsafe extern "system" fn() -> i32> = unsafe { entry(table.as_ptr(), 0) };
        assert!(none.is_none());
    }
}
