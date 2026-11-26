//! The 2D world's path, sampling, raycast and reachability queries behind
//! `NavigationWorld2D.cs`.
//!
//! Async path handles live in a process-global registry keyed by a non-zero
//! `u64` id, as the 3D handles do. Lookups are short (poll, take, destroy),
//! so one `Mutex` guards it.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use acacia_navigation2d::{NavPath2D, NavigationWorld2D, PathHandle2D};
use acacia_scripting_core::abi::{ArgError, Out, query_out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_resource_optional;
use acacia_scripting_core::{FfiVec2, report};

use crate::agent::{vec2_from_ffi, vec2_to_ffi, write_path2d_into_buffer};
use crate::status::{
    ERROR_INVALID_ARG, ERROR_INVALID_HANDLE, ERROR_NO_WORLD, ERROR_PENDING, FFI_ERROR, FFI_FALSE,
    FFI_TRUE, ffi_bool,
};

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

/// An async path. A finished one is kept, so a "probe the size, then copy"
/// pair of takes reads the same path.
enum HandleState {
    Pending(PathHandle2D),
    Ready(NavPath2D),
}

struct HandleRegistry {
    next_id: u64,
    entries: HashMap<u64, HandleState>,
}

impl HandleRegistry {
    fn insert(&mut self, handle: PathHandle2D) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).unwrap_or(1);
        self.entries.insert(id, HandleState::Pending(handle));
        id
    }
}

fn lock_registry() -> MutexGuard<'static, HandleRegistry> {
    static REGISTRY: OnceLock<Mutex<HandleRegistry>> = OnceLock::new();
    REGISTRY
        .get_or_init(|| {
            Mutex::new(HandleRegistry {
                next_id: 1,
                entries: HashMap::new(),
            })
        })
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Run `query` on the 2D world. When it cannot run, the error buffer says why
/// and the error is the status a path query returns for it.
fn query_world<T>(query: impl FnOnce(&NavigationWorld2D) -> T) -> Result<T, i32> {
    match read_resource_optional::<NavigationWorld2D, _>(query) {
        Some(Some(value)) => Ok(value),
        Some(None) => {
            set_last_error("NavigationWorld2D resource not found");
            Err(ERROR_INVALID_ARG)
        }
        None => {
            set_last_error("no world pointer set");
            Err(ERROR_NO_WORLD)
        }
    }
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
    // SAFETY: C# passes `out_waypoints` as `out_capacity` writable waypoints, or null.
    let out_waypoints = match unsafe { query_out_slice(out_waypoints, out_capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out_waypoints", err);
            return ERROR_INVALID_ARG;
        }
    };
    match query_world(|nav| nav.find_path(vec2_from_ffi(start), vec2_from_ffi(goal), agent_type_id))
    {
        Ok(path) => write_path2d_into_buffer(
            &path,
            out_waypoints,
            out_capacity,
            out_count,
            out_is_complete,
            out_total_length,
        ),
        Err(status) => status,
    }
}

/// Begin an async pathfind. Returns a non-zero handle, or 0 when the 2D world
/// is missing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_find_path_async(
    start: FfiVec2,
    goal: FfiVec2,
    agent_type_id: u32,
) -> u64 {
    match query_world(|nav| {
        nav.find_path_async(vec2_from_ffi(start), vec2_from_ffi(goal), agent_type_id)
    }) {
        Ok(handle) => lock_registry().insert(handle),
        Err(_) => 0,
    }
}

/// Whether the async handle has produced a result; false for invalid handles.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_path_handle_is_complete(handle: u64) -> bool {
    match lock_registry().entries.get(&handle) {
        Some(HandleState::Ready(_)) => true,
        Some(HandleState::Pending(pending)) => pending.is_complete(),
        None => false,
    }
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
    // SAFETY: C# passes `out_waypoints` as `out_capacity` writable waypoints, or null.
    let out_waypoints = match unsafe { query_out_slice(out_waypoints, out_capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out_waypoints", err);
            return ERROR_INVALID_ARG;
        }
    };
    let mut registry = lock_registry();
    let Some(entry) = registry.entries.get_mut(&handle) else {
        return ERROR_INVALID_HANDLE;
    };
    if let HandleState::Pending(pending) = entry {
        match pending.try_take() {
            Some(path) => *entry = HandleState::Ready(path),
            None => return ERROR_PENDING,
        }
    }
    match entry {
        HandleState::Ready(path) => write_path2d_into_buffer(
            path,
            out_waypoints,
            out_capacity,
            out_count,
            out_is_complete,
            out_total_length,
        ),
        HandleState::Pending(_) => ERROR_PENDING,
    }
}

/// Release an async path handle. No-op for unknown ids.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_path_handle_destroy(handle: u64) {
    lock_registry().entries.remove(&handle);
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
    if out_hit.is_null() {
        report("out_hit", ArgError::Null { len: None });
        return FFI_ERROR;
    }
    match query_world(|nav| {
        nav.sample_position(vec2_from_ffi(world_pos), max_distance, agent_type_id)
    }) {
        Ok(Some(hit)) => {
            out_hit.write(FfiNavMeshHit2D {
                position: vec2_to_ffi(hit.position),
                normal: vec2_to_ffi(hit.normal),
                distance: hit.distance,
                polygon_index: hit.polygon_index,
                area: u32::from(hit.area),
            });
            FFI_TRUE
        }
        Ok(None) => FFI_FALSE,
        Err(_) => FFI_ERROR,
    }
}

/// Trace a ray across the navmesh. Returns `FFI_TRUE` when the ray left the
/// navmesh; the farthest point it reached is written into `out_hit` either
/// way.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_raycast(
    start: FfiVec2,
    end: FfiVec2,
    agent_type_id: u32,
    out_hit: Out<'_, FfiNavMeshHit2D>,
) -> u8 {
    if out_hit.is_null() {
        report("out_hit", ArgError::Null { len: None });
        return FFI_ERROR;
    }
    match query_world(|nav| nav.raycast(vec2_from_ffi(start), vec2_from_ffi(end), agent_type_id)) {
        Ok(Some(result)) => {
            out_hit.write(FfiNavMeshHit2D {
                position: vec2_to_ffi(result.position),
                normal: vec2_to_ffi(result.normal),
                distance: result.distance,
                polygon_index: u32::MAX,
                area: 0,
            });
            // `hit` means the ray reached its end on the navmesh; the managed
            // API answers whether it left.
            ffi_bool(!result.hit)
        }
        Ok(None) => FFI_FALSE,
        Err(_) => FFI_ERROR,
    }
}

/// Whether `goal` is reachable from `start` for the agent type.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav2d_is_reachable(
    start: FfiVec2,
    goal: FfiVec2,
    agent_type_id: u32,
) -> u8 {
    query_world(|nav| nav.is_reachable(vec2_from_ffi(start), vec2_from_ffi(goal), agent_type_id))
        .map_or(FFI_ERROR, ffi_bool)
}
