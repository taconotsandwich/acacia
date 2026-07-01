use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use acacia_navigation::{NavigationWorld, PathHandle};

use super::*;

/// State of an async pathfind handle. We promote the underlying `PathHandle`
/// into an owned `NavPath` once the result is available, so that repeated
/// `try_take` calls (e.g. "probe size then copy") return the same path
/// without re-resolving the channel.
pub(super) enum HandleState {
    Pending(PathHandle),
    Ready(acacia_navigation::NavPath),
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

    pub(super) fn insert(&mut self, handle: PathHandle) -> u64 {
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
