//! FFI bridge for the navigation crates. Mirrors the contract declared in
//! `crates/acacia-bindgen/api/navigation.toml`. All exported functions are
//! callable from the C# scripting layer via `[DllImport("acacia_ffi")]`.
//!
//! Async pathfind handles are stored in a process-global registry keyed by
//! a non-zero `u64` id. The registry is guarded by a `Mutex`; the contention
//! is low because lookups are short-lived (poll, take, destroy).

#[cfg(any(feature = "acacia-navigation2d", feature = "acacia-navigation3d"))]
use acacia_core::Entity;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_resource_optional};
#[cfg(any(feature = "acacia-navigation2d", feature = "acacia-navigation3d"))]
use acacia_scripting_core::ffi::access::{
    read_world as with_world, write_component_or_report, write_world as with_world_mut,
};
#[cfg(any(feature = "acacia-navigation2d", feature = "acacia-navigation3d"))]
use acacia_scripting_core::FfiEntity;
#[cfg(feature = "acacia-navigation2d")]
use acacia_scripting_core::FfiVec2;
use acacia_scripting_core::{FfiVec3, StatusCode};
#[cfg(feature = "acacia-navigation2d")]
use glam::Vec2;
use glam::Vec3;

/// FFI-safe navmesh hit result. Mirrors `acacia_navigation_core::NavMeshHit3D` but
/// uses primitive-only fields so the C# side can `Marshal.PtrToStructure` it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiNavMeshHit {
    pub position: FfiVec3,
    pub normal: FfiVec3,
    pub distance: f32,
    pub polygon_index: u32,
    pub area: u32,
}

/// FFI-safe view of an off-mesh link an agent is currently traversing.
/// Primitive-only so the C# side can `Marshal.PtrToStructure` it. The link's
/// tag (UTF-8 bytes, length given by `tag_len`) is fetched separately via
/// [`acacia_nav_agent_get_current_off_mesh_link_tag`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiOffMeshLinkData {
    pub start: FfiVec3,
    pub end: FfiVec3,
    pub bidirectional: u8,
    pub area: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub width: f32,
    pub tag_len: u32,
}

/// Status code returned by acacia_nav_find_path / try_take when the path
/// buffer is too small to hold the entire path. The returned value is the
/// number of waypoints actually written; the out_count slot is filled with
/// the requested total length so the caller can grow and retry.
const TRUNCATED: i32 = -1;
const ERROR_INVALID_ARG: i32 = -2;
const ERROR_NO_WORLD: i32 = -3;
const ERROR_INVALID_HANDLE: i32 = -4;
const ERROR_PENDING: i32 = -5;
const FFI_FALSE: u8 = 0;
const FFI_TRUE: u8 = 1;
const FFI_ERROR: u8 = 255;

fn ffi_bool(value: bool) -> u8 {
    if value {
        FFI_TRUE
    } else {
        FFI_FALSE
    }
}

fn vec3_from_ffi(v: FfiVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

#[cfg(feature = "acacia-navigation2d")]
fn vec2_from_ffi(v: FfiVec2) -> Vec2 {
    Vec2::new(v.x, v.y)
}

#[cfg(feature = "acacia-navigation3d")]
fn write_vec3(out: *mut FfiVec3, v: Vec3) {
    unsafe {
        *out = FfiVec3 {
            x: v.x,
            y: v.y,
            z: v.z,
        };
    }
}

#[cfg(feature = "acacia-navigation2d")]
fn write_vec2(out: *mut FfiVec2, v: Vec2) {
    unsafe {
        *out = FfiVec2 { x: v.x, y: v.y };
    }
}

/// Copy waypoints into the caller buffer and record total counts.
///
/// Returns the number of waypoints written (always <= capacity). When the
/// path is longer than `capacity`, the function returns `TRUNCATED` and
/// writes the requested total point count into `*out_count`.
///
/// # Safety
///
/// `out_waypoints` must be writable for `capacity` `FfiVec3` elements (or
/// null when capacity == 0). The other out-pointers must each be valid or
/// null (in which case the field is skipped).
unsafe fn write_path_into_buffer(
    path: &acacia_navigation_core::NavPath3D,
    out_waypoints: *mut FfiVec3,
    capacity: u32,
    out_count: *mut u32,
    out_is_complete: *mut u8,
    out_total_length: *mut f32,
) -> i32 {
    let waypoints = path.waypoints();
    let total = waypoints.len() as u32;
    let writeable = total.min(capacity);
    if !out_waypoints.is_null() && writeable > 0 {
        for (i, w) in waypoints.iter().take(writeable as usize).enumerate() {
            unsafe {
                *out_waypoints.add(i) = FfiVec3 {
                    x: w.x,
                    y: w.y,
                    z: w.z,
                };
            }
        }
    }
    if !out_count.is_null() {
        unsafe { *out_count = total };
    }
    if !out_is_complete.is_null() {
        unsafe { *out_is_complete = path.is_complete() as u8 };
    }
    if !out_total_length.is_null() {
        unsafe { *out_total_length = path.total_length() };
    }
    if total > capacity {
        TRUNCATED
    } else {
        writeable as i32
    }
}

#[cfg(any(feature = "acacia-navigation2d", feature = "acacia-navigation3d"))]
fn entity_or_default(ffi: FfiEntity) -> Entity {
    Entity::from(ffi)
}

mod path;
pub use path::*;
#[cfg(all(test, feature = "acacia-navigation2d", feature = "acacia-navigation3d"))]
use path::{HandleRegistry, HandleState};

#[cfg(feature = "acacia-navigation3d")]
mod agent3d;
#[cfg(feature = "acacia-navigation3d")]
pub use agent3d::*;

#[cfg(feature = "acacia-navigation2d")]
mod agent2d;
#[cfg(feature = "acacia-navigation2d")]
pub use agent2d::*;

mod bake;
pub use bake::*;

// The navigation FFI test suite exercises the 2D and 3D agent exports together
// and shares a 3D navmesh fixture, so it compiles only when both navigation
// packages are enabled. `agent2d`/`agent3d` above are each gated on their own
// package, so a single-dimension build would leave the other's exports absent.
#[cfg(all(test, feature = "acacia-navigation2d", feature = "acacia-navigation3d"))]
#[path = "../tests/ffi/navigation/mod.rs"]
mod tests;
