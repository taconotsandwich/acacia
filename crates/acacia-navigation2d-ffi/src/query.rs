//! The 2D world's path, sampling, raycast and reachability queries behind
//! `NavigationWorld2D.cs`.

use acacia_core::Vector2;
use acacia_ffi_abi::{ArgError, Out, query_out_slice};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation_ffi::query::{
    AsyncPathTable, query_world_resource, sample_world_resource, write_path_into_buffer,
};
use acacia_navigation_ffi::status::{ERROR_INVALID_ARG, FFI_ERROR, FFI_FALSE, FFI_TRUE, ffi_bool};
use acacia_navigation2d::{NavMeshHit2D, NavRaycastHit2D, NavigationWorld2D, PathHandle2D};
use acacia_scripting_core::{FfiVec2, report};

use crate::agent::{vec2_from_ffi, vec2_to_ffi};

/// The C layout of [`acacia_navigation2d::NavMeshHit2D`] for the managed side.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiNavMeshHit2D {
    pub position: FfiVec2,
    pub normal: FfiVec2,
    pub distance: f32,
    pub polygon_index: u32,
    pub area: u32,
}

/// The C layout of [`acacia_navigation2d::NavRaycastHit2D`] for the managed
/// side. `reason` is a `NavRaycastReason`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiNavRaycastHit2D {
    pub point: FfiVec2,
    pub normal: FfiVec2,
    pub distance: f32,
    pub reason: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

static ASYNC_PATHS: AsyncPathTable<Vector2, PathHandle2D> = AsyncPathTable::new();

fn hit_to_ffi(hit: &NavMeshHit2D) -> FfiNavMeshHit2D {
    FfiNavMeshHit2D {
        position: vec2_to_ffi(hit.position),
        normal: vec2_to_ffi(hit.normal),
        distance: hit.distance,
        polygon_index: hit.polygon_index,
        area: u32::from(hit.area.value()),
    }
}

fn ray_to_ffi(hit: &NavRaycastHit2D) -> FfiNavRaycastHit2D {
    FfiNavRaycastHit2D {
        point: vec2_to_ffi(hit.point),
        normal: vec2_to_ffi(hit.normal),
        distance: hit.distance,
        reason: hit.reason as u8,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

fn query_world<T>(query: impl FnOnce(&NavigationWorld2D) -> T) -> Result<T, i32> {
    query_world_resource("NavigationWorld2D resource not found", query)
}

/// Synchronously compute a path. Returns the number of waypoints written, or
/// a negative status code (`TRUNCATED`, `ERROR_*`).
///
/// # Safety
///
/// `out_waypoints` points to `out_capacity` writable `FfiVec2` slots, or is
/// null to ask only for the counts.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav2d_find_path(
    start: FfiVec2,
    goal: FfiVec2,
    agent_type_id: u32,
    out_waypoints: *mut FfiVec2,
    out_capacity: u32,
    out_count: Out<'_, u32>,
    out_is_complete: Out<'_, u8>,
    out_total_length: Out<'_, f32>,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_waypoints` as `out_capacity` writable waypoints, or null.
        let out_waypoints = match unsafe { query_out_slice(out_waypoints, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_waypoints", err);
                return ERROR_INVALID_ARG;
            }
        };
        match query_world(|nav| {
            nav.find_path(
                vec2_from_ffi(start),
                vec2_from_ffi(goal),
                NavAgentTypeId::new(agent_type_id),
            )
        }) {
            Ok(path) => write_path_into_buffer(
                &path,
                out_waypoints,
                out_capacity,
                out_count,
                out_is_complete,
                out_total_length,
                vec2_to_ffi,
            ),
            Err(status) => status,
        }
    })
}

/// Begin an async pathfind. Returns a non-zero handle, or 0 when the 2D world
/// is missing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_find_path_async(start: FfiVec2, goal: FfiVec2, agent_type_id: u32) -> u64 {
    acacia_ffi_abi::guard(|| {
        match query_world(|nav| {
            nav.find_path_async(
                vec2_from_ffi(start),
                vec2_from_ffi(goal),
                NavAgentTypeId::new(agent_type_id),
            )
        }) {
            Ok(handle) => ASYNC_PATHS.insert(handle),
            Err(_) => 0,
        }
    })
}

/// Whether the async handle has produced a result; false for invalid handles.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_path_handle_is_complete(handle: u64) -> bool {
    acacia_ffi_abi::guard(|| ASYNC_PATHS.is_complete(handle, PathHandle2D::is_complete))
}

/// Copy the result of an async pathfind. Returns the number of waypoints
/// written, or a negative status code (`ERROR_INVALID_HANDLE`,
/// `ERROR_PENDING`, `TRUNCATED`). The handle keeps its result until
/// [`acacia_nav2d_path_handle_destroy`].
///
/// # Safety
///
/// `out_waypoints` points to `out_capacity` writable `FfiVec2` slots, or is
/// null to ask only for the counts.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav2d_path_handle_try_take(
    handle: u64,
    out_waypoints: *mut FfiVec2,
    out_capacity: u32,
    out_count: Out<'_, u32>,
    out_is_complete: Out<'_, u8>,
    out_total_length: Out<'_, f32>,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `out_waypoints` addresses `out_capacity` writable slots, or is null.
        unsafe {
            ASYNC_PATHS.try_take(
                handle,
                out_waypoints,
                out_capacity,
                out_count,
                out_is_complete,
                out_total_length,
                PathHandle2D::try_take,
                vec2_to_ffi,
            )
        }
    })
}

/// Release an async path handle. No-op for unknown ids.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_path_handle_destroy(handle: u64) {
    acacia_ffi_abi::guard(|| {
        ASYNC_PATHS.remove(handle);
    })
}

/// Find the nearest navmesh point within `max_distance` of `world_pos`.
/// Returns `FFI_TRUE` and fills `out_hit` when one was found.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_sample_position(
    world_pos: FfiVec2,
    max_distance: f32,
    agent_type_id: u32,
    out_hit: Out<'_, FfiNavMeshHit2D>,
) -> u8 {
    acacia_ffi_abi::guard(|| {
        if out_hit.is_null() {
            report("out_hit", ArgError::Null { len: None });
            return FFI_ERROR;
        }
        match sample_world_resource::<NavigationWorld2D, _>("NavigationWorld2D resource not found", |nav| {
            nav.sample_position(
                vec2_from_ffi(world_pos),
                max_distance,
                NavAgentTypeId::new(agent_type_id),
            )
        }) {
            Ok(Some(hit)) => {
                out_hit.write(hit_to_ffi(&hit));
                FFI_TRUE
            }
            Ok(None) => FFI_FALSE,
            Err(status) => status,
        }
    })
}

/// Trace a ray across the navmesh. Returns `FFI_FALSE` when the whole way to
/// `end` is walkable, or `FFI_TRUE` and fills `out_hit` with where and why the
/// ray stopped.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_raycast(
    start: FfiVec2,
    end: FfiVec2,
    agent_type_id: u32,
    out_hit: Out<'_, FfiNavRaycastHit2D>,
) -> u8 {
    acacia_ffi_abi::guard(|| {
        if out_hit.is_null() {
            report("out_hit", ArgError::Null { len: None });
            return FFI_ERROR;
        }
        match sample_world_resource::<NavigationWorld2D, _>("NavigationWorld2D resource not found", |nav| {
            nav.raycast(
                vec2_from_ffi(start),
                vec2_from_ffi(end),
                NavAgentTypeId::new(agent_type_id),
            )
        }) {
            Ok(Some(hit)) => {
                out_hit.write(ray_to_ffi(&hit));
                FFI_TRUE
            }
            Ok(None) => FFI_FALSE,
            Err(status) => status,
        }
    })
}

/// Whether `goal` is reachable from `start` for the agent type.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_is_reachable(start: FfiVec2, goal: FfiVec2, agent_type_id: u32) -> u8 {
    acacia_ffi_abi::guard(|| {
        sample_world_resource::<NavigationWorld2D, _>("NavigationWorld2D resource not found", |nav| {
            nav.is_reachable(
                vec2_from_ffi(start),
                vec2_from_ffi(goal),
                NavAgentTypeId::new(agent_type_id),
            )
        })
        .map_or_else(|status| status, ffi_bool)
    })
}
