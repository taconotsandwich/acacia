//! FFI bridge for `acacia-navigation`. Mirrors the contract declared in
//! `crates/acacia-bindgen/api/navigation.toml`. All exported functions are
//! callable from the C# scripting layer via `[DllImport("acacia_ffi")]`.
//!
//! Async pathfind handles are stored in a process-global registry keyed by
//! a non-zero `u64` id. The registry is guarded by a `Mutex`; the contention
//! is low because lookups are short-lived (poll, take, destroy).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use acacia_core::Entity;
use acacia_navigation::{NavigationWorld, PathHandle};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiVec2, FfiVec3, StatusCode};
use glam::{Vec2, Vec3};

/// FFI-safe navmesh hit result. Mirrors `acacia_navigation::NavMeshHit` but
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

/// State of an async pathfind handle. We promote the underlying `PathHandle`
/// into an owned `NavPath` once the result is available, so that repeated
/// `try_take` calls (e.g. "probe size then copy") return the same path
/// without re-resolving the channel.
enum HandleState {
    Pending(PathHandle),
    Ready(acacia_navigation::NavPath),
}

/// Registry of active async pathfind handles. The `destroy` call removes the
/// entry; calling `try_take` on a destroyed handle returns ERROR_INVALID_HANDLE.
struct HandleRegistry {
    next_id: u64,
    entries: HashMap<u64, HandleState>,
}

impl HandleRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            entries: HashMap::new(),
        }
    }

    fn insert(&mut self, handle: PathHandle) -> u64 {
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

fn vec3_from_ffi(v: FfiVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

fn vec2_from_ffi(v: FfiVec2) -> Vec2 {
    Vec2::new(v.x, v.y)
}

fn write_vec3(out: *mut FfiVec3, v: Vec3) {
    unsafe {
        *out = FfiVec3 {
            x: v.x,
            y: v.y,
            z: v.z,
        };
    }
}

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
    path: &acacia_navigation::NavPath,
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

/// Synchronously compute a path. Returns the number of waypoints written, or
/// a negative status code on error (see TRUNCATED, ERROR_*).
///
/// # Safety
///
/// All out-pointers may be null (skipped) or point to writable memory of the
/// declared size; `out_waypoints` must remain valid for at least `out_capacity`
/// `FfiVec3` elements when non-null.
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_find_path(
    start: FfiVec3,
    goal: FfiVec3,
    agent_type_id: u32,
    out_waypoints: *mut FfiVec3,
    out_capacity: u32,
    out_count: *mut u32,
    out_is_complete: *mut u8,
    out_total_length: *mut f32,
) -> i32 {
    let path = with_world(|world| match world.get_resource::<NavigationWorld>() {
        Some(nav) => Some(nav.find_path(vec3_from_ffi(start), vec3_from_ffi(goal), agent_type_id)),
        None => {
            set_last_error("NavigationWorld resource not found");
            None
        }
    });

    match path {
        Some(Some(path)) => unsafe {
            write_path_into_buffer(
                &path,
                out_waypoints,
                out_capacity,
                out_count,
                out_is_complete,
                out_total_length,
            )
        },
        Some(None) => ERROR_INVALID_ARG,
        None => {
            set_last_error("no world pointer set");
            ERROR_NO_WORLD
        }
    }
}

/// Begin an async pathfind. Returns 0 on error (no NavigationWorld), or a
/// non-zero opaque handle id on success.
///
/// # Safety
///
/// Safe to call from any thread that has the world pointer set.
#[no_mangle]
pub extern "C" fn acacia_nav_find_path_async(
    start: FfiVec3,
    goal: FfiVec3,
    agent_type_id: u32,
) -> u64 {
    let handle = match with_world_mut(|world| {
        world.get_resource::<NavigationWorld>().map(|nav| {
            nav.find_path_async(vec3_from_ffi(start), vec3_from_ffi(goal), agent_type_id)
        })
    }) {
        Some(Some(handle)) => handle,
        Some(None) => {
            set_last_error("NavigationWorld resource not found");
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
#[no_mangle]
pub extern "C" fn acacia_nav_path_handle_is_complete(handle: u64) -> bool {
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
/// registry (and must be destroyed via [`acacia_nav_path_handle_destroy`]).
///
/// # Safety
///
/// Out-pointers must be valid or null. `out_waypoints` must be valid for at
/// least `out_capacity` `FfiVec3` elements when non-null.
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_path_handle_try_take(
    handle: u64,
    out_waypoints: *mut FfiVec3,
    out_capacity: u32,
    out_count: *mut u32,
    out_is_complete: *mut u8,
    out_total_length: *mut f32,
) -> i32 {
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
        Some(HandleState::Ready(path)) => unsafe {
            write_path_into_buffer(
                path,
                out_waypoints,
                out_capacity,
                out_count,
                out_is_complete,
                out_total_length,
            )
        },
        _ => ERROR_INVALID_HANDLE,
    }
}

/// Release an async pathfind handle. No-op for handle 0 or unknown ids.
#[no_mangle]
pub extern "C" fn acacia_nav_path_handle_destroy(handle: u64) {
    if handle == 0 {
        return;
    }
    let mut registry = lock_registry();
    registry.entries.remove(&handle);
}

/// Find the nearest point on the navmesh within `max_distance` of `world_pos`.
/// Returns true and fills `out_hit` if a point was found.
///
/// # Safety
///
/// `out_hit` may be null (in which case `false` is always returned).
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_sample_position(
    world_pos: FfiVec3,
    max_distance: f32,
    agent_type_id: u32,
    out_hit: *mut FfiNavMeshHit,
) -> u8 {
    if out_hit.is_null() {
        set_last_error("out_hit must not be null");
        return FFI_ERROR;
    }
    let hit = match with_world(|world| match world.get_resource::<NavigationWorld>() {
        Some(nav) => Ok(nav.sample_position(vec3_from_ffi(world_pos), max_distance, agent_type_id)),
        None => {
            set_last_error("NavigationWorld resource not found");
            Err(())
        }
    }) {
        Some(Ok(hit)) => hit,
        Some(Err(())) => return FFI_ERROR,
        None => {
            set_last_error("no world pointer set");
            return FFI_ERROR;
        }
    };
    match hit {
        Some(hit) => {
            unsafe {
                *out_hit = FfiNavMeshHit {
                    position: FfiVec3 {
                        x: hit.position.x,
                        y: hit.position.y,
                        z: hit.position.z,
                    },
                    normal: FfiVec3 {
                        x: hit.normal.x,
                        y: hit.normal.y,
                        z: hit.normal.z,
                    },
                    distance: hit.distance,
                    polygon_index: hit.polygon_index,
                    area: hit.area as u32,
                };
            }
            FFI_TRUE
        }
        None => FFI_FALSE,
    }
}

/// Trace a ray across the navmesh surface. Returns true if the ray exited
/// the mesh (hit an edge); the exit point is written into `out_hit`.
///
/// # Safety
///
/// `out_hit` may be null (in which case `false` is always returned).
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_raycast(
    start: FfiVec3,
    end: FfiVec3,
    agent_type_id: u32,
    out_hit: *mut FfiNavMeshHit,
) -> u8 {
    if out_hit.is_null() {
        set_last_error("out_hit must not be null");
        return FFI_ERROR;
    }
    let result = match with_world(|world| match world.get_resource::<NavigationWorld>() {
        Some(nav) => Ok(nav
            .get_query(agent_type_id)
            .map(|q| q.raycast(vec3_from_ffi(start), vec3_from_ffi(end)))),
        None => {
            set_last_error("NavigationWorld resource not found");
            Err(())
        }
    }) {
        Some(Ok(result)) => result,
        Some(Err(())) => return FFI_ERROR,
        None => {
            set_last_error("no world pointer set");
            return FFI_ERROR;
        }
    };
    match result {
        Some(result) => {
            unsafe {
                *out_hit = FfiNavMeshHit {
                    position: FfiVec3 {
                        x: result.position.x,
                        y: result.position.y,
                        z: result.position.z,
                    },
                    normal: FfiVec3 {
                        x: result.normal.x,
                        y: result.normal.y,
                        z: result.normal.z,
                    },
                    distance: result.distance,
                    polygon_index: u32::MAX,
                    area: 0,
                };
            }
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
#[no_mangle]
pub extern "C" fn acacia_nav_is_reachable(start: FfiVec3, goal: FfiVec3, agent_type_id: u32) -> u8 {
    match with_world(|world| match world.get_resource::<NavigationWorld>() {
        Some(nav) => Ok(nav.is_reachable(vec3_from_ffi(start), vec3_from_ffi(goal), agent_type_id)),
        None => {
            set_last_error("NavigationWorld resource not found");
            Err(())
        }
    }) {
        Some(Ok(reachable)) => ffi_bool(reachable),
        Some(Err(())) => FFI_ERROR,
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Set the traversal cost for an area on the given agent type's query engine.
#[no_mangle]
pub extern "C" fn acacia_nav_set_area_cost(
    agent_type_id: u32,
    area_index: u32,
    cost: f32,
) -> StatusCode {
    if area_index > u8::MAX as u32 {
        set_last_error("area index out of range");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        world
            .get_resource_mut::<NavigationWorld>()
            .and_then(|nav| nav.query_mut(agent_type_id))
            .map(|q| {
                q.set_area_cost(area_index as u8, cost);
                StatusCode::Ok
            })
    }) {
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("no navmesh loaded for agent type");
            StatusCode::ComponentNotFound
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the traversal cost for an area on the given agent type's query engine.
/// Returns NaN when no navmesh is loaded for the agent type, the area index is
/// out of range, or no world pointer is installed.
#[no_mangle]
pub extern "C" fn acacia_nav_get_area_cost(agent_type_id: u32, area_index: u32) -> f32 {
    if area_index > u8::MAX as u32 {
        set_last_error("area index out of range");
        return f32::NAN;
    }
    match with_world(|world| match world.get_resource::<NavigationWorld>() {
        Some(nav) => nav
            .get_query(agent_type_id)
            .map(|q| q.area_cost(area_index as u8))
            .unwrap_or_else(|| {
                set_last_error("no navmesh loaded for agent type");
                f32::NAN
            }),
        None => {
            set_last_error("NavigationWorld resource not found");
            f32::NAN
        }
    }) {
        Some(cost) => cost,
        None => {
            set_last_error("no world pointer set");
            f32::NAN
        }
    }
}

fn entity_or_default(ffi: FfiEntity) -> Entity {
    Entity::from(ffi)
}

mod agent3d;
pub use agent3d::*;

mod agent2d;
pub use agent2d::*;

mod bake;
pub use bake::*;

#[cfg(test)]
#[path = "navigation/tests.rs"]
mod tests;
