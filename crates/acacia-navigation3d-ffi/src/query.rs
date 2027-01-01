use acacia_core::Vector3;
use acacia_ffi_abi::{ArgError, Out, query_out_slice};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation_ffi::query::{
    AsyncPathTable, query_world_resource, sample_world_resource, write_path_into_buffer,
};
use acacia_navigation_ffi::status::{ERROR_INVALID_ARG, FFI_ERROR, FFI_FALSE, FFI_TRUE, ffi_bool};
use acacia_navigation3d::{NavMeshHit3D, NavRaycastHit3D, NavigationWorld3D, PathHandle3D};
use acacia_scripting_core::{FfiVec3, report};

use crate::agent::{vec3_from_ffi, vec3_to_ffi};

/// FFI-safe navmesh hit result. Mirrors `acacia_navigation3d::NavMeshHit3D` but
/// uses primitive-only fields so the C# side can `Marshal.PtrToStructure` it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiNavMeshHit3D {
    pub position: FfiVec3,
    pub normal: FfiVec3,
    pub distance: f32,
    pub polygon_index: u32,
    pub area: u32,
}

/// The C layout of [`acacia_navigation3d::NavRaycastHit3D`] for the managed
/// side. `reason` is a `NavRaycastReason`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiNavRaycastHit3D {
    pub point: FfiVec3,
    pub normal: FfiVec3,
    pub distance: f32,
    pub reason: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

static ASYNC_PATHS: AsyncPathTable<Vector3, PathHandle3D> = AsyncPathTable::new();

fn hit_to_ffi(hit: &NavMeshHit3D) -> FfiNavMeshHit3D {
    FfiNavMeshHit3D {
        position: vec3_to_ffi(hit.position),
        normal: vec3_to_ffi(hit.normal),
        distance: hit.distance,
        polygon_index: hit.polygon_index,
        area: u32::from(hit.area.value()),
    }
}

fn ray_to_ffi(hit: &NavRaycastHit3D) -> FfiNavRaycastHit3D {
    FfiNavRaycastHit3D {
        point: vec3_to_ffi(hit.point),
        normal: vec3_to_ffi(hit.normal),
        distance: hit.distance,
        reason: hit.reason as u8,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Synchronously compute a path. Returns the number of waypoints written, or
/// a negative status code on error (see TRUNCATED, ERROR_*).
///
/// # Safety
///
/// `out_waypoints` points to `out_capacity` writable `FfiVec3` slots, or is
/// null to ask only for the counts.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav3d_find_path(
    start: FfiVec3,
    goal: FfiVec3,
    agent_type_id: u32,
    out_waypoints: *mut FfiVec3,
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
        match query_world_resource::<NavigationWorld3D, _>("NavigationWorld3D resource not found", |nav| {
            nav.find_path(
                vec3_from_ffi(start),
                vec3_from_ffi(goal),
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
                vec3_to_ffi,
            ),
            Err(status) => status,
        }
    })
}

/// Begin an async pathfind. Returns 0 on error (no NavigationWorld3D), or a
/// non-zero opaque handle id on success.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_find_path_async(start: FfiVec3, goal: FfiVec3, agent_type_id: u32) -> u64 {
    acacia_ffi_abi::guard(|| {
        match query_world_resource::<NavigationWorld3D, _>("NavigationWorld3D resource not found", |nav| {
            nav.find_path_async(
                vec3_from_ffi(start),
                vec3_from_ffi(goal),
                NavAgentTypeId::new(agent_type_id),
            )
        }) {
            Ok(handle) => ASYNC_PATHS.insert(handle),
            Err(_) => 0,
        }
    })
}

/// Whether the async handle has produced a result. Returns false for invalid handles.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_path_handle_is_complete(handle: u64) -> bool {
    acacia_ffi_abi::guard(|| ASYNC_PATHS.is_complete(handle, PathHandle3D::is_complete))
}

/// Consume the result from an async pathfind handle. Returns the number of
/// waypoints written, or a negative status code (ERROR_INVALID_HANDLE,
/// ERROR_PENDING, TRUNCATED).
///
/// # Safety
///
/// `out_waypoints` points to `out_capacity` writable `FfiVec3` slots, or is
/// null to ask only for the counts.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav3d_path_handle_try_take(
    handle: u64,
    out_waypoints: *mut FfiVec3,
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
                PathHandle3D::try_take,
                vec3_to_ffi,
            )
        }
    })
}

/// Release an async pathfind handle. No-op for handle 0 or unknown ids.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_path_handle_destroy(handle: u64) {
    acacia_ffi_abi::guard(|| {
        ASYNC_PATHS.remove(handle);
    })
}

/// Find the nearest point on the navmesh within `max_distance` of `world_pos`.
/// Returns true and fills `out_hit` if a point was found.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_sample_position(
    world_pos: FfiVec3,
    max_distance: f32,
    agent_type_id: u32,
    out_hit: Out<'_, FfiNavMeshHit3D>,
) -> u8 {
    acacia_ffi_abi::guard(|| {
        if out_hit.is_null() {
            report("out_hit", ArgError::Null { len: None });
            return FFI_ERROR;
        }
        match sample_world_resource::<NavigationWorld3D, _>("NavigationWorld3D resource not found", |nav| {
            nav.sample_position(
                vec3_from_ffi(world_pos),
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
pub extern "C" fn acacia_nav3d_raycast(
    start: FfiVec3,
    end: FfiVec3,
    agent_type_id: u32,
    out_hit: Out<'_, FfiNavRaycastHit3D>,
) -> u8 {
    acacia_ffi_abi::guard(|| {
        if out_hit.is_null() {
            report("out_hit", ArgError::Null { len: None });
            return FFI_ERROR;
        }
        match sample_world_resource::<NavigationWorld3D, _>("NavigationWorld3D resource not found", |nav| {
            nav.raycast(
                vec3_from_ffi(start),
                vec3_from_ffi(end),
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

/// Whether `goal` is reachable from `start` for the given agent type.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_is_reachable(start: FfiVec3, goal: FfiVec3, agent_type_id: u32) -> u8 {
    acacia_ffi_abi::guard(|| {
        sample_world_resource::<NavigationWorld3D, _>("NavigationWorld3D resource not found", |nav| {
            nav.is_reachable(
                vec3_from_ffi(start),
                vec3_from_ffi(goal),
                NavAgentTypeId::new(agent_type_id),
            )
        })
        .map_or_else(|status| status, ffi_bool)
    })
}
