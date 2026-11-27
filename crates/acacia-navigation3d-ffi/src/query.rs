use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use acacia_navigation3d::{NavPath3D, NavigationWorld3D, PathHandle3D};
use acacia_scripting_core::abi::{ArgError, query_out_slice};
use acacia_scripting_core::report;

use crate::managed::{FfiNavMeshHit3D, vec3_from_ffi, write_path_into_buffer};
use crate::status::{
    ERROR_INVALID_ARG, ERROR_INVALID_HANDLE, ERROR_NO_WORLD, ERROR_PENDING, FFI_ERROR, FFI_FALSE,
    FFI_TRUE, ffi_bool,
};
use acacia_scripting_core::FfiVec3;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_resource_optional};

/// State of an async pathfind handle. We promote the underlying `PathHandle3D`
/// into an owned `NavPath3D` once the result is available, so that repeated
/// `try_take` calls (e.g. "probe size then copy") return the same path
/// without re-resolving the channel.
pub(super) enum HandleState {
    Pending(PathHandle3D),
    Ready(NavPath3D),
}

/// Registry of active async pathfind handles. The `destroy` call removes the
/// entry; calling `try_take` on a destroyed handle returns ERROR_INVALID_HANDLE.
pub(super) struct HandleRegistry {
    next_id: u64,
    pub(super) entries: HashMap<u64, HandleState>,
}

impl HandleRegistry {
    pub(super) fn new() -> Self {
        Self {
            next_id: 1,
            entries: HashMap::new(),
        }
    }

    pub(super) fn insert(&mut self, handle: PathHandle3D) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).unwrap_or(1);
        self.entries.insert(id, HandleState::Pending(handle));
        id
    }
}

fn handle_registry() -> &'static Mutex<HandleRegistry> {
    static REGISTRY: OnceLock<Mutex<HandleRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HandleRegistry::new()))
}

fn lock_registry() -> std::sync::MutexGuard<'static, HandleRegistry> {
    match handle_registry().lock() {
        Ok(reg) => reg,
        Err(poison) => poison.into_inner(),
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
    // SAFETY: C# passes `out_waypoints` as `out_capacity` writable waypoints, or null.
    let out_waypoints = match unsafe { query_out_slice(out_waypoints, out_capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out_waypoints", err);
            return ERROR_INVALID_ARG;
        }
    };
    let path = match read_resource_optional::<NavigationWorld3D, _>(|nav| {
        nav.find_path(vec3_from_ffi(start), vec3_from_ffi(goal), agent_type_id)
    }) {
        Some(Some(path)) => Some(path),
        Some(None) => {
            set_last_error("NavigationWorld3D resource not found");
            None
        }
        None => {
            set_last_error("no world pointer set");
            return ERROR_NO_WORLD;
        }
    };

    match path {
        Some(path) => write_path_into_buffer(
            &path,
            out_waypoints,
            out_capacity,
            out_count,
            out_is_complete,
            out_total_length,
        ),
        None => ERROR_INVALID_ARG,
    }
}

/// Begin an async pathfind. Returns 0 on error (no NavigationWorld3D), or a
/// non-zero opaque handle id on success.
///
/// # Safety
///
/// Safe to call from any thread that has the world pointer set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_find_path_async(
    start: FfiVec3,
    goal: FfiVec3,
    agent_type_id: u32,
) -> u64 {
    let handle = match write_resource_optional::<NavigationWorld3D, _>(|nav| {
        nav.find_path_async(vec3_from_ffi(start), vec3_from_ffi(goal), agent_type_id)
    }) {
        Some(Some(handle)) => handle,
        Some(None) => {
            set_last_error("NavigationWorld3D resource not found");
            return 0;
        }
        None => {
            set_last_error("no world pointer set");
            return 0;
        }
    };

    let mut registry = lock_registry();
    registry.insert(handle)
}

/// Whether the async handle has produced a result.
///
/// Returns false for invalid handles.
///
/// # Safety
///
/// Safe to call from any thread.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_path_handle_is_complete(handle: u64) -> bool {
    if handle == 0 {
        return false;
    }
    let registry = lock_registry();
    match registry.entries.get(&handle) {
        Some(HandleState::Ready(_)) => true,
        Some(HandleState::Pending(h)) => h.is_complete(),
        None => false,
    }
}

/// Consume the result from an async pathfind handle. Returns the number of
/// waypoints written, or a negative status code (ERROR_INVALID_HANDLE,
/// ERROR_PENDING, TRUNCATED).
///
/// On success the handle's result is consumed; the handle remains in the
/// registry (and must be destroyed via [`acacia_nav3d_path_handle_destroy`]).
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
    // SAFETY: C# passes `out_waypoints` as `out_capacity` writable waypoints, or null.
    let out_waypoints = match unsafe { query_out_slice(out_waypoints, out_capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out_waypoints", err);
            return ERROR_INVALID_ARG;
        }
    };
    if handle == 0 {
        return ERROR_INVALID_HANDLE;
    }
    let mut registry = lock_registry();
    // Promote a pending handle to ready when the worker thread has produced
    // a result. The promoted path stays in the registry so subsequent calls
    // (e.g. "probe size, then copy") see the same data.
    if let Some(entry) = registry.entries.get_mut(&handle) {
        if let HandleState::Pending(h) = entry {
            match h.try_take() {
                Some(path) => *entry = HandleState::Ready(path),
                None => return ERROR_PENDING,
            }
        }
    } else {
        return ERROR_INVALID_HANDLE;
    }

    match registry.entries.get(&handle) {
        Some(HandleState::Ready(path)) => write_path_into_buffer(
            path,
            out_waypoints,
            out_capacity,
            out_count,
            out_is_complete,
            out_total_length,
        ),
        _ => ERROR_INVALID_HANDLE,
    }
}

/// Release an async pathfind handle. No-op for handle 0 or unknown ids.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_path_handle_destroy(handle: u64) {
    if handle == 0 {
        return;
    }
    let mut registry = lock_registry();
    registry.entries.remove(&handle);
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
    if out_hit.is_null() {
        report("out_hit", ArgError::Null { len: None });
        return FFI_ERROR;
    }
    let hit = match read_resource_optional::<NavigationWorld3D, _>(|nav| {
        nav.sample_position(vec3_from_ffi(world_pos), max_distance, agent_type_id)
    }) {
        Some(Some(hit)) => hit,
        Some(None) => {
            set_last_error("NavigationWorld3D resource not found");
            return FFI_ERROR;
        }
        None => {
            set_last_error("no world pointer set");
            return FFI_ERROR;
        }
    };
    match hit {
        Some(hit) => {
            out_hit.write(FfiNavMeshHit3D {
                position: FfiVec3::from(hit.position),
                normal: FfiVec3::from(hit.normal),
                distance: hit.distance,
                polygon_index: hit.polygon_index,
                area: hit.area as u32,
            });
            FFI_TRUE
        }
        None => FFI_FALSE,
    }
}

/// Trace a ray across the navmesh surface. Returns true if the ray exited
/// the mesh (hit an edge); the exit point is written into `out_hit`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_raycast(
    start: FfiVec3,
    end: FfiVec3,
    agent_type_id: u32,
    out_hit: Out<'_, FfiNavMeshHit3D>,
) -> u8 {
    if out_hit.is_null() {
        report("out_hit", ArgError::Null { len: None });
        return FFI_ERROR;
    }
    let result = match read_resource_optional::<NavigationWorld3D, _>(|nav| {
        nav.raycast(vec3_from_ffi(start), vec3_from_ffi(end), agent_type_id)
    }) {
        Some(Some(result)) => result,
        Some(None) => {
            set_last_error("NavigationWorld3D resource not found");
            return FFI_ERROR;
        }
        None => {
            set_last_error("no world pointer set");
            return FFI_ERROR;
        }
    };
    match result {
        Some(result) => {
            out_hit.write(FfiNavMeshHit3D {
                position: FfiVec3::from(result.position),
                normal: FfiVec3::from(result.normal),
                distance: result.distance,
                polygon_index: u32::MAX,
                area: 0,
            });
            // hit == true means the ray reached the end without leaving;
            // for the C# API we surface "did the ray leave the navmesh".
            ffi_bool(!result.hit)
        }
        None => FFI_FALSE,
    }
}

/// Whether `goal` is reachable from `start` for the given agent type.
///
/// # Safety
///
/// Safe to call from any thread that has the world pointer set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_is_reachable(
    start: FfiVec3,
    goal: FfiVec3,
    agent_type_id: u32,
) -> u8 {
    match read_resource_optional::<NavigationWorld3D, _>(|nav| {
        nav.is_reachable(vec3_from_ffi(start), vec3_from_ffi(goal), agent_type_id)
    }) {
        Some(Some(reachable)) => ffi_bool(reachable),
        Some(None) => {
            set_last_error("NavigationWorld3D resource not found");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}
