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
use acacia_ecs::{LocalTransform2D, LocalTransform3D};
use acacia_navigation::bake::{BakeSurface, NavMeshBakeSettings, NavMeshBuilder, TiledBakeOutput};
use acacia_navigation::{
    AgentType, NavMeshAgent, NavMeshAgent2D, NavigationWorld, PathHandle, TileCoord,
};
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

/// Set the destination for an entity's NavMeshAgent. Returns true if the
/// destination changed.
#[no_mangle]
pub extern "C" fn acacia_nav_agent_set_destination(entity: FfiEntity, target: FfiVec3) -> u8 {
    let e = entity_or_default(entity);
    with_world_mut(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return FFI_ERROR;
        }
        match world.get_component_mut::<NavMeshAgent>(e) {
            Some(agent) => ffi_bool(agent.set_destination(vec3_from_ffi(target))),
            None => {
                set_last_error("entity has no NavMeshAgent");
                FFI_ERROR
            }
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        FFI_ERROR
    })
}

/// Cancel the active path on the entity's NavMeshAgent.
#[no_mangle]
pub extern "C" fn acacia_nav_agent_reset_path(entity: FfiEntity) -> StatusCode {
    let e = entity_or_default(entity);
    match with_world_mut(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<NavMeshAgent>(e) {
            Some(agent) => {
                agent.reset_path();
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no NavMeshAgent");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Move the entity by a relative offset, without touching its
/// `NavMeshAgent` destination or cached path. Used by gameplay code that
/// wants to nudge the agent (e.g. knockback, dodge) while preserving the
/// pathfinding state. Updates `LocalTransform3D.position` in place.
#[no_mangle]
pub extern "C" fn acacia_nav_agent_move(entity: FfiEntity, offset: FfiVec3) -> StatusCode {
    let e = entity_or_default(entity);
    let off = vec3_from_ffi(offset);
    match with_world_mut(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if world.get_component::<NavMeshAgent>(e).is_none() {
            set_last_error("entity has no NavMeshAgent");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component_mut::<LocalTransform3D>(e) {
            Some(local) => {
                local.position += off;
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no LocalTransform3D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Teleport the entity's NavMeshAgent and invalidate its cached path.
#[no_mangle]
pub extern "C" fn acacia_nav_agent_warp(entity: FfiEntity, position: FfiVec3) -> StatusCode {
    let e = entity_or_default(entity);
    match with_world_mut(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<NavMeshAgent>(e) {
            Some(agent) => {
                agent.warp(vec3_from_ffi(position));
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no NavMeshAgent");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Mark the active off-mesh link traversal complete on the entity's
/// NavMeshAgent.
#[no_mangle]
pub extern "C" fn acacia_nav_agent_complete_off_mesh_link(entity: FfiEntity) -> StatusCode {
    let e = entity_or_default(entity);
    match with_world_mut(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<NavMeshAgent>(e) {
            Some(agent) => {
                agent.complete_off_mesh_link();
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no NavMeshAgent");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the current velocity of the entity's NavMeshAgent.
///
/// # Safety
///
/// `out` may be null (in which case `false` is always returned).
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_agent_get_velocity(entity: FfiEntity, out: *mut FfiVec3) -> u8 {
    if out.is_null() {
        set_last_error("out must not be null");
        return FFI_ERROR;
    }
    let e = entity_or_default(entity);
    let velocity = with_world(|world| {
        world
            .get_component::<NavMeshAgent>(e)
            .map(|agent| agent.velocity())
    });
    match velocity {
        Some(Some(v)) => {
            write_vec3(out, v);
            FFI_TRUE
        }
        Some(None) => {
            set_last_error("entity has no NavMeshAgent");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Read the pre-RVO preferred velocity of the entity's NavMeshAgent. Differs
/// from [`acacia_nav_agent_get_velocity`] only when RVO avoidance has
/// adjusted the velocity to avoid collisions.
///
/// # Safety
///
/// `out` may be null (in which case `false` is always returned).
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_agent_get_desired_velocity(
    entity: FfiEntity,
    out: *mut FfiVec3,
) -> u8 {
    if out.is_null() {
        set_last_error("out must not be null");
        return FFI_ERROR;
    }
    let e = entity_or_default(entity);
    let velocity = with_world(|world| {
        world
            .get_component::<NavMeshAgent>(e)
            .map(|agent| agent.desired_velocity())
    });
    match velocity {
        Some(Some(v)) => {
            // SAFETY: `out` is non-null and writable; verified above.
            write_vec3(out, v);
            FFI_TRUE
        }
        Some(None) => {
            set_last_error("entity has no NavMeshAgent");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Whether the entity's NavMeshAgent currently has a computed path.
#[no_mangle]
pub extern "C" fn acacia_nav_agent_has_path(entity: FfiEntity) -> u8 {
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent>(e)
            .map(|agent| !agent.path().is_empty())
    }) {
        Some(Some(has_path)) => ffi_bool(has_path),
        Some(None) => {
            set_last_error("entity has no NavMeshAgent");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Whether the entity's NavMeshAgent has an active destination but no path
/// computed yet.
#[no_mangle]
pub extern "C" fn acacia_nav_agent_path_pending(entity: FfiEntity) -> u8 {
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent>(e)
            .map(|agent| agent.destination().is_some() && agent.path().is_empty())
    }) {
        Some(Some(pending)) => ffi_bool(pending),
        Some(None) => {
            set_last_error("entity has no NavMeshAgent");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Whether the entity's NavMeshAgent is currently paused at an off-mesh link.
#[no_mangle]
pub extern "C" fn acacia_nav_agent_is_on_off_mesh_link(entity: FfiEntity) -> u8 {
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent>(e)
            .map(|agent| agent.is_on_off_mesh_link())
    }) {
        Some(Some(on_link)) => ffi_bool(on_link),
        Some(None) => {
            set_last_error("entity has no NavMeshAgent");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Read the entity's currently-active off-mesh link descriptor. Returns
/// `true` and fills `out_data` when the agent is paused at a link;
/// `false` otherwise. The tag bytes are exposed separately via
/// [`acacia_nav_agent_get_current_off_mesh_link_tag`].
///
/// # Safety
///
/// `out_data` may be null (returns `false`) or point to a writable
/// [`FfiOffMeshLinkData`] value.
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_agent_get_current_off_mesh_link(
    entity: FfiEntity,
    out_data: *mut FfiOffMeshLinkData,
) -> u8 {
    if out_data.is_null() {
        set_last_error("out_data must not be null");
        return FFI_ERROR;
    }
    let e = entity_or_default(entity);
    let snapshot = with_world(|world| {
        world
            .get_component::<NavMeshAgent>(e)
            .and_then(|agent| agent.current_off_mesh_link().cloned())
    });
    match snapshot {
        Some(Some(link)) => {
            // SAFETY: caller asserts `out_data` is writable when non-null.
            unsafe {
                *out_data = FfiOffMeshLinkData {
                    start: FfiVec3 {
                        x: link.start.x,
                        y: link.start.y,
                        z: link.start.z,
                    },
                    end: FfiVec3 {
                        x: link.end.x,
                        y: link.end.y,
                        z: link.end.z,
                    },
                    bidirectional: link.bidirectional as u8,
                    area: link.area,
                    _pad0: 0,
                    _pad1: 0,
                    width: link.width,
                    tag_len: link.tag.len() as u32,
                };
            }
            FFI_TRUE
        }
        Some(None) => {
            if with_world(|world| world.get_component::<NavMeshAgent>(e).is_some()).unwrap_or(false)
            {
                FFI_FALSE
            } else {
                set_last_error("entity has no NavMeshAgent");
                FFI_ERROR
            }
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Copy the UTF-8 tag bytes of the entity's active off-mesh link into
/// `out_tag`. Returns the number of bytes written, or `TRUNCATED` (negative)
/// when the buffer is smaller than the tag.
///
/// Returns `0` when the agent has no active link (or no agent component).
///
/// # Safety
///
/// `out_tag` may be null when `out_capacity == 0`; otherwise it must be
/// writable for at least `out_capacity` `u8` bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_agent_get_current_off_mesh_link_tag(
    entity: FfiEntity,
    out_tag: *mut u8,
    out_capacity: u32,
) -> i32 {
    let e = entity_or_default(entity);
    let tag = with_world(|world| {
        world
            .get_component::<NavMeshAgent>(e)
            .and_then(|agent| agent.current_off_mesh_link().map(|l| l.tag.clone()))
    });
    let tag = match tag {
        Some(Some(t)) => t,
        Some(None) => {
            if with_world(|world| world.get_component::<NavMeshAgent>(e).is_some()).unwrap_or(false)
            {
                return 0;
            }
            set_last_error("entity has no NavMeshAgent");
            return ERROR_INVALID_ARG;
        }
        None => {
            set_last_error("no world pointer set");
            return ERROR_NO_WORLD;
        }
    };
    let bytes = tag.as_bytes();
    let total = bytes.len();
    if total > out_capacity as usize {
        return TRUNCATED;
    }
    if !out_tag.is_null() && total > 0 {
        // SAFETY: caller asserts `out_tag` is writable for at least
        // `out_capacity` bytes, and `total <= out_capacity` by the
        // check above.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_tag, total);
        }
    }
    total as i32
}

unsafe fn write_path2d_into_buffer(
    path: &acacia_navigation::NavPath,
    out_waypoints: *mut FfiVec2,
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
                *out_waypoints.add(i) = FfiVec2 { x: w.x, y: w.z };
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
        return TRUNCATED;
    }
    total as i32
}

/// Whether the entity's NavMeshAgent has reached its destination.
#[no_mangle]
pub extern "C" fn acacia_nav_agent_has_reached(entity: FfiEntity) -> u8 {
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent>(e)
            .map(|agent| agent.has_reached_destination())
    }) {
        Some(Some(reached)) => ffi_bool(reached),
        Some(None) => {
            set_last_error("entity has no NavMeshAgent");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Read the destination of the entity's NavMeshAgent. Returns true and fills
/// `out` if a destination is set.
///
/// # Safety
///
/// `out` may be null (in which case `false` is always returned).
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_agent_get_destination(
    entity: FfiEntity,
    out: *mut FfiVec3,
) -> u8 {
    if out.is_null() {
        set_last_error("out must not be null");
        return FFI_ERROR;
    }
    let e = entity_or_default(entity);
    let destination = with_world(|world| {
        world
            .get_component::<NavMeshAgent>(e)
            .and_then(|agent| agent.destination())
    });
    match destination {
        Some(Some(d)) => {
            write_vec3(out, d);
            FFI_TRUE
        }
        Some(None) => {
            if with_world(|world| world.get_component::<NavMeshAgent>(e).is_some()).unwrap_or(false)
            {
                FFI_FALSE
            } else {
                set_last_error("entity has no NavMeshAgent");
                FFI_ERROR
            }
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Distance from the next waypoint through the remaining path on the entity's
/// NavMeshAgent. Returns 0.0 for an idle agent and NaN on invalid runtime state.
#[no_mangle]
pub extern "C" fn acacia_nav_agent_remaining_distance(entity: FfiEntity) -> f32 {
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent>(e)
            .map(|agent| agent.remaining_distance())
    }) {
        Some(Some(distance)) => distance,
        Some(None) => {
            set_last_error("entity has no NavMeshAgent");
            f32::NAN
        }
        None => {
            set_last_error("no world pointer set");
            f32::NAN
        }
    }
}

/// Copy the entity's NavMeshAgent path into the caller buffer. See
/// `acacia_nav_find_path` for the return-code contract.
///
/// # Safety
///
/// Out-pointers may be null (skipped) or valid. `out_waypoints` must be
/// valid for at least `out_capacity` `FfiVec3` elements when non-null.
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_agent_get_path(
    entity: FfiEntity,
    out_waypoints: *mut FfiVec3,
    out_capacity: u32,
    out_count: *mut u32,
    out_is_complete: *mut u8,
    out_total_length: *mut f32,
) -> i32 {
    let e = entity_or_default(entity);
    let path_owned = with_world(|world| {
        world
            .get_component::<NavMeshAgent>(e)
            .map(|agent| agent.path().clone())
    });
    match path_owned {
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
        None => ERROR_NO_WORLD,
    }
}

/// Set the destination for an entity's NavMeshAgent2D. Returns true if the
/// destination changed.
#[no_mangle]
pub extern "C" fn acacia_nav_agent2d_set_destination(entity: FfiEntity, target: FfiVec2) -> u8 {
    let e = entity_or_default(entity);
    with_world_mut(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return FFI_ERROR;
        }
        match world.get_component_mut::<NavMeshAgent2D>(e) {
            Some(agent) => ffi_bool(agent.set_destination(vec2_from_ffi(target))),
            None => {
                set_last_error("entity has no NavMeshAgent2D");
                FFI_ERROR
            }
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        FFI_ERROR
    })
}

/// Cancel the active path on the entity's NavMeshAgent2D.
#[no_mangle]
pub extern "C" fn acacia_nav_agent2d_reset_path(entity: FfiEntity) -> StatusCode {
    let e = entity_or_default(entity);
    match with_world_mut(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<NavMeshAgent2D>(e) {
            Some(agent) => {
                agent.reset_path();
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no NavMeshAgent2D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Move the entity by a relative 2D offset without touching destination state.
#[no_mangle]
pub extern "C" fn acacia_nav_agent2d_move(entity: FfiEntity, offset: FfiVec2) -> StatusCode {
    let e = entity_or_default(entity);
    let off = vec2_from_ffi(offset);
    match with_world_mut(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if world.get_component::<NavMeshAgent2D>(e).is_none() {
            set_last_error("entity has no NavMeshAgent2D");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component_mut::<LocalTransform2D>(e) {
            Some(local) => {
                local.position += off;
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no LocalTransform2D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Teleport the entity's NavMeshAgent2D and invalidate its cached path.
#[no_mangle]
pub extern "C" fn acacia_nav_agent2d_warp(entity: FfiEntity, position: FfiVec2) -> StatusCode {
    let e = entity_or_default(entity);
    match with_world_mut(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<NavMeshAgent2D>(e) {
            Some(agent) => {
                agent.warp(vec2_from_ffi(position));
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no NavMeshAgent2D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the current velocity of the entity's NavMeshAgent2D.
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_agent2d_get_velocity(
    entity: FfiEntity,
    out: *mut FfiVec2,
) -> u8 {
    if out.is_null() {
        set_last_error("out must not be null");
        return FFI_ERROR;
    }
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent2D>(e)
            .map(|agent| agent.velocity())
    }) {
        Some(Some(v)) => {
            write_vec2(out, v);
            FFI_TRUE
        }
        Some(None) => {
            set_last_error("entity has no NavMeshAgent2D");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Read the pre-RVO preferred velocity of the entity's NavMeshAgent2D.
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_agent2d_get_desired_velocity(
    entity: FfiEntity,
    out: *mut FfiVec2,
) -> u8 {
    if out.is_null() {
        set_last_error("out must not be null");
        return FFI_ERROR;
    }
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent2D>(e)
            .map(|agent| agent.desired_velocity())
    }) {
        Some(Some(v)) => {
            write_vec2(out, v);
            FFI_TRUE
        }
        Some(None) => {
            set_last_error("entity has no NavMeshAgent2D");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Whether the entity's NavMeshAgent2D currently has a computed path.
#[no_mangle]
pub extern "C" fn acacia_nav_agent2d_has_path(entity: FfiEntity) -> u8 {
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent2D>(e)
            .map(|agent| !agent.path().is_empty())
    }) {
        Some(Some(has)) => ffi_bool(has),
        Some(None) => {
            set_last_error("entity has no NavMeshAgent2D");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Whether NavMeshAgent2D has a destination but no computed path yet.
#[no_mangle]
pub extern "C" fn acacia_nav_agent2d_path_pending(entity: FfiEntity) -> u8 {
    let e = entity_or_default(entity);
    match with_world(|world| {
        world.get_component::<NavMeshAgent2D>(e).map(|agent| {
            agent.destination().is_some()
                && agent.path().is_empty()
                && !agent.has_reached_destination()
        })
    }) {
        Some(Some(pending)) => ffi_bool(pending),
        Some(None) => {
            set_last_error("entity has no NavMeshAgent2D");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Whether the entity's NavMeshAgent2D has reached its destination.
#[no_mangle]
pub extern "C" fn acacia_nav_agent2d_has_reached(entity: FfiEntity) -> u8 {
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent2D>(e)
            .map(|agent| agent.has_reached_destination())
    }) {
        Some(Some(reached)) => ffi_bool(reached),
        Some(None) => {
            set_last_error("entity has no NavMeshAgent2D");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Read the destination of the entity's NavMeshAgent2D.
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_agent2d_get_destination(
    entity: FfiEntity,
    out: *mut FfiVec2,
) -> u8 {
    if out.is_null() {
        set_last_error("out must not be null");
        return FFI_ERROR;
    }
    let e = entity_or_default(entity);
    let destination = with_world(|world| {
        world
            .get_component::<NavMeshAgent2D>(e)
            .and_then(|agent| agent.destination())
    });
    match destination {
        Some(Some(d)) => {
            write_vec2(out, d);
            FFI_TRUE
        }
        Some(None) => {
            if with_world(|world| world.get_component::<NavMeshAgent2D>(e).is_some())
                .unwrap_or(false)
            {
                FFI_FALSE
            } else {
                set_last_error("entity has no NavMeshAgent2D");
                FFI_ERROR
            }
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Distance from the next waypoint through the remaining path.
#[no_mangle]
pub extern "C" fn acacia_nav_agent2d_remaining_distance(entity: FfiEntity) -> f32 {
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent2D>(e)
            .map(|agent| agent.remaining_distance())
    }) {
        Some(Some(distance)) => distance,
        Some(None) => {
            set_last_error("entity has no NavMeshAgent2D");
            f32::NAN
        }
        None => {
            set_last_error("no world pointer set");
            f32::NAN
        }
    }
}

/// Copy the entity's NavMeshAgent2D path into the caller buffer.
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_agent2d_get_path(
    entity: FfiEntity,
    out_waypoints: *mut FfiVec2,
    out_capacity: u32,
    out_count: *mut u32,
    out_is_complete: *mut u8,
    out_total_length: *mut f32,
) -> i32 {
    let e = entity_or_default(entity);
    let path_owned = with_world(|world| {
        world
            .get_component::<NavMeshAgent2D>(e)
            .map(|agent| agent.path().clone())
    });
    match path_owned {
        Some(Some(path)) => unsafe {
            write_path2d_into_buffer(
                &path,
                out_waypoints,
                out_capacity,
                out_count,
                out_is_complete,
                out_total_length,
            )
        },
        Some(None) => ERROR_INVALID_ARG,
        None => ERROR_NO_WORLD,
    }
}

// =========================================================================
// Tile-aware bake FFI (wrap-and-split, iterator-handle pattern).
// =========================================================================

/// Flat bake-settings struct mirroring [`NavMeshBakeSettings`] minus the
/// optional bounds field (callers wanting custom bounds can bake on the
/// Rust side; this FFI uses auto-bounds for simplicity). All fields map
/// 1-to-1 onto the Rust struct so scripts can author settings with the
/// same defaults.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiNavMeshBakeSettings {
    pub cell_size: f32,
    pub cell_height: f32,
    pub min_region_area: u32,
    pub merge_region_area: u32,
    pub max_edge_length: f32,
    pub max_simplification_error: f32,
    pub max_verts_per_poly: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub detail_sample_distance: f32,
    pub detail_sample_max_error: f32,
    pub two_sided_surfaces: u8,
    pub _pad3: u8,
    pub _pad4: u8,
    pub _pad5: u8,
}

impl From<FfiNavMeshBakeSettings> for NavMeshBakeSettings {
    fn from(value: FfiNavMeshBakeSettings) -> Self {
        Self {
            cell_size: value.cell_size,
            cell_height: value.cell_height,
            min_region_area: value.min_region_area,
            merge_region_area: value.merge_region_area,
            max_edge_length: value.max_edge_length,
            max_simplification_error: value.max_simplification_error,
            max_verts_per_poly: value.max_verts_per_poly,
            detail_sample_distance: value.detail_sample_distance,
            detail_sample_max_error: value.detail_sample_max_error,
            bounds: None,
            two_sided_surfaces: value.two_sided_surfaces != 0,
        }
    }
}

/// Process-global slab keyed by `u64` iterator handle, each entry holding
/// the per-tile ATIL bytes produced by a [`NavMeshBuilder::bake_tiled`]
/// call. Entries are explicitly destroyed via
/// [`acacia_nav_bake_tiled_destroy`]; failure to destroy leaks the slab
/// entry until the process exits.
struct BakeTiledEntry {
    /// Sorted tile list for stable iteration order across calls. The slot
    /// index in this vector is the `index` parameter exposed via the FFI
    /// `get_tile` / `copy_bytes` exports.
    tiles: Vec<(TileCoord, Vec<u8>)>,
}

struct BakeTiledRegistry {
    next_id: u64,
    entries: HashMap<u64, BakeTiledEntry>,
}

impl BakeTiledRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            entries: HashMap::new(),
        }
    }
}

fn bake_tiled_registry() -> &'static Mutex<BakeTiledRegistry> {
    static REGISTRY: OnceLock<Mutex<BakeTiledRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(BakeTiledRegistry::new()))
}

fn lock_bake_tiled_registry() -> std::sync::MutexGuard<'static, BakeTiledRegistry> {
    match bake_tiled_registry().lock() {
        Ok(g) => g,
        Err(poison) => poison.into_inner(),
    }
}

fn insert_bake_tiled_output(output: TiledBakeOutput) -> u64 {
    let mut tiles: Vec<(TileCoord, Vec<u8>)> = output.tiles.into_iter().collect();
    // Stable iteration order: ascending by (x, z) so script callers see
    // deterministic indices regardless of the underlying HashMap.
    tiles.sort_by(|a, b| (a.0.x, a.0.z).cmp(&(b.0.x, b.0.z)));
    let mut reg = lock_bake_tiled_registry();
    let id = reg.next_id;
    reg.next_id = reg.next_id.checked_add(1).unwrap_or(1);
    reg.entries.insert(id, BakeTiledEntry { tiles });
    id
}

/// Sibling of [`insert_bake_tiled_output`] reachable from
/// [`crate::ffi::navigation_builder`]. The two callers funnel through the
/// same registry so the existing `_count` / `_get_tile` / `_copy_bytes` /
/// `_destroy` exports work uniformly regardless of whether the iterator
/// handle came from the flat bake export or the builder bake export.
pub(crate) fn insert_bake_tiled_output_for_builder(output: TiledBakeOutput) -> u64 {
    insert_bake_tiled_output(output)
}

/// Bake a tile-aware navmesh from caller-supplied surface geometry. Returns
/// a non-zero iterator handle on success; 0 on error (last-error is set).
///
/// The bake uses the default `AgentType` with id `agent_type_id` overridden,
/// matching the existing `acacia_nav_*` convention that callers identify
/// agent types by id rather than authoring full type records.
///
/// # Deprecated path
///
/// This flat export accepts only a single surface and no obstacle /
/// area-modifier / off-mesh-link input. New callers should stage their
/// bake input via [`crate::ffi::navigation_builder::acacia_nav_builder_create`]
/// and friends, then drive the bake through
/// [`crate::ffi::navigation_builder::acacia_nav_builder_bake_tiled`]. This
/// flat export is retained for backward compatibility with existing C#
/// callers and will continue to work for simple single-surface bakes.
///
/// # Safety
///
/// `vertices` must point to `vertex_count` valid `FfiVec3` elements (or be
/// null when `vertex_count == 0`). `indices` must point to `index_count`
/// valid `u32` elements (or be null when `index_count == 0`).
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_bake_tiled(
    vertices: *const FfiVec3,
    vertex_count: u32,
    indices: *const u32,
    index_count: u32,
    settings: FfiNavMeshBakeSettings,
    tile_size: f32,
    agent_type_id: u32,
) -> u64 {
    if vertex_count == 0 || index_count == 0 {
        set_last_error("bake_tiled requires at least one surface triangle");
        return 0;
    }
    if vertices.is_null() || indices.is_null() {
        set_last_error("bake_tiled vertex/index pointer is null");
        return 0;
    }
    if !tile_size.is_finite() || tile_size <= 0.0 {
        set_last_error("bake_tiled tile_size must be positive and finite");
        return 0;
    }

    // SAFETY: caller asserts pointer validity for the declared lengths.
    let raw_verts: &[FfiVec3] =
        unsafe { std::slice::from_raw_parts(vertices, vertex_count as usize) };
    let raw_indices: &[u32] = unsafe { std::slice::from_raw_parts(indices, index_count as usize) };
    let verts: Vec<Vec3> = raw_verts.iter().map(|v| Vec3::new(v.x, v.y, v.z)).collect();

    let surface = BakeSurface {
        vertices: verts,
        indices: raw_indices.to_vec(),
        area_override: None,
    };
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(surface);

    let mut agent = AgentType::default();
    agent.id = agent_type_id;
    let bake_settings: NavMeshBakeSettings = settings.into();

    let output = match builder.bake_tiled(tile_size, &agent, &bake_settings) {
        Ok(o) => o,
        Err(err) => {
            set_last_error(&format!("bake_tiled failed: {err}"));
            return 0;
        }
    };

    insert_bake_tiled_output(output)
}

/// Number of tiles produced by `handle`. Returns -1 when the handle is
/// invalid.
#[no_mangle]
pub extern "C" fn acacia_nav_bake_tiled_count(handle: u64) -> i32 {
    if handle == 0 {
        return -1;
    }
    let reg = lock_bake_tiled_registry();
    match reg.entries.get(&handle) {
        Some(entry) => entry.tiles.len() as i32,
        None => -1,
    }
}

/// Fetch the tile coordinate and required byte-buffer length for the tile
/// at iterator slot `index`. Returns `true` on success; `false` when the
/// handle is invalid or `index` is out of range.
///
/// # Safety
///
/// Each out-pointer may be null (skipped) or point to a writable slot of
/// the declared size.
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_bake_tiled_get_tile(
    handle: u64,
    index: u32,
    out_x: *mut i32,
    out_z: *mut i32,
    out_byte_len: *mut u32,
) -> bool {
    if handle == 0 {
        return false;
    }
    let reg = lock_bake_tiled_registry();
    let entry = match reg.entries.get(&handle) {
        Some(e) => e,
        None => return false,
    };
    let slot = match entry.tiles.get(index as usize) {
        Some(s) => s,
        None => return false,
    };
    if !out_x.is_null() {
        // SAFETY: caller asserts writability.
        unsafe { *out_x = slot.0.x };
    }
    if !out_z.is_null() {
        unsafe { *out_z = slot.0.z };
    }
    if !out_byte_len.is_null() {
        unsafe { *out_byte_len = slot.1.len() as u32 };
    }
    true
}

/// Copy the ATIL bytes for the tile at iterator slot `index` into the
/// caller buffer. Returns the number of bytes written, or `-1` when the
/// buffer is too small. Returns `-2` (ERROR_INVALID_ARG) for invalid
/// handle / out-of-range index.
///
/// # Safety
///
/// `out_buf` must point to `buf_cap` writable bytes (or be null when
/// `buf_cap == 0`).
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_bake_tiled_copy_bytes(
    handle: u64,
    index: u32,
    out_buf: *mut u8,
    buf_cap: u32,
) -> i32 {
    if handle == 0 {
        return ERROR_INVALID_ARG;
    }
    let reg = lock_bake_tiled_registry();
    let entry = match reg.entries.get(&handle) {
        Some(e) => e,
        None => return ERROR_INVALID_ARG,
    };
    let slot = match entry.tiles.get(index as usize) {
        Some(s) => s,
        None => return ERROR_INVALID_ARG,
    };
    let bytes = &slot.1;
    let total = bytes.len();
    if total > buf_cap as usize {
        return TRUNCATED;
    }
    if !out_buf.is_null() && total > 0 {
        // SAFETY: caller asserts the buffer is at least `buf_cap` bytes,
        // and `total <= buf_cap` per the check above.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, total);
        }
    }
    total as i32
}

/// Release the iterator slab entry identified by `handle`. Returns `true`
/// when an entry was removed; `false` for handle 0 / unknown ids.
#[no_mangle]
pub extern "C" fn acacia_nav_bake_tiled_destroy(handle: u64) -> bool {
    if handle == 0 {
        return false;
    }
    let mut reg = lock_bake_tiled_registry();
    reg.entries.remove(&handle).is_some()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use acacia_ecs::world::World;
    use acacia_navigation::area::AREA_WALKABLE;
    use acacia_navigation::navmesh::{NavMesh, NavMeshPolygon};
    use acacia_navigation::{NavBvh, NavigationWorld};
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    use super::*;

    fn flat_grid_navmesh(width: usize, depth: usize) -> NavMesh {
        let cols = width + 1;
        let rows = depth + 1;
        let mut vertices: Vec<Vec3> = Vec::with_capacity(cols * rows);
        for r in 0..rows {
            for c in 0..cols {
                vertices.push(Vec3::new(c as f32, 0.0, r as f32));
            }
        }
        let idx = |c: usize, r: usize| -> u32 { (r * cols + c) as u32 };
        let triangle_idx =
            |c: usize, r: usize, kind: usize| -> u32 { ((r * width + c) * 2 + kind) as u32 };

        let mut polys: Vec<NavMeshPolygon> = Vec::with_capacity(width * depth * 2);
        let mut area_ids: Vec<u8> = Vec::with_capacity(width * depth * 2);
        for r in 0..depth {
            for c in 0..width {
                let mut t_a_n = [NavMeshPolygon::SENTINEL; 6];
                if r > 0 {
                    t_a_n[0] = triangle_idx(c, r - 1, 1);
                }
                t_a_n[1] = triangle_idx(c, r, 1);
                if c > 0 {
                    t_a_n[2] = triangle_idx(c - 1, r, 1);
                }
                polys.push(make_triangle(
                    [idx(c, r), idx(c + 1, r), idx(c, r + 1)],
                    [t_a_n[0], t_a_n[1], t_a_n[2]],
                    AREA_WALKABLE,
                ));
                area_ids.push(AREA_WALKABLE);

                let mut t_b_n = [NavMeshPolygon::SENTINEL; 6];
                if c + 1 < width {
                    t_b_n[0] = triangle_idx(c + 1, r, 0);
                }
                if r + 1 < depth {
                    t_b_n[1] = triangle_idx(c, r + 1, 0);
                }
                t_b_n[2] = triangle_idx(c, r, 0);
                polys.push(make_triangle(
                    [idx(c + 1, r), idx(c + 1, r + 1), idx(c, r + 1)],
                    [t_b_n[0], t_b_n[1], t_b_n[2]],
                    AREA_WALKABLE,
                ));
                area_ids.push(AREA_WALKABLE);
            }
        }

        let mut mesh = NavMesh::new(0);
        let bvh = NavBvh::build(&polys, &vertices);
        mesh.set_for_test(vertices, polys, area_ids, bvh);
        mesh
    }

    fn make_triangle(verts: [u32; 3], neighbors: [u32; 3], area: u8) -> NavMeshPolygon {
        let mut vertex_indices = [NavMeshPolygon::SENTINEL; 6];
        vertex_indices[0] = verts[0];
        vertex_indices[1] = verts[1];
        vertex_indices[2] = verts[2];
        let mut ns = [NavMeshPolygon::SENTINEL; 6];
        ns[0] = neighbors[0];
        ns[1] = neighbors[1];
        ns[2] = neighbors[2];
        NavMeshPolygon {
            vertex_indices,
            neighbors: ns,
            vertex_count: 3,
            area,
        }
    }

    fn setup_world_with_navmesh() -> World {
        let mut world = World::new();
        world.register_component::<NavMeshAgent>("NavMeshAgent");
        let mut nav = NavigationWorld::new();
        nav.load_navmesh(0, flat_grid_navmesh(10, 10));
        world.insert_resource(nav);
        world
    }

    fn ffi_vec3(x: f32, y: f32, z: f32) -> FfiVec3 {
        FfiVec3 { x, y, z }
    }

    fn ffi_vec2(x: f32, y: f32) -> FfiVec2 {
        FfiVec2 { x, y }
    }

    #[test]
    fn handle_registry_allocates_nonzero() {
        let mut reg = HandleRegistry::new();
        let id = reg.insert(PathHandle::ready_empty());
        assert_ne!(id, 0);
        assert!(matches!(
            reg.entries.get(&id),
            Some(HandleState::Pending(_))
        ));
    }

    #[test]
    fn handle_registry_destroy_removes_entry() {
        let mut reg = HandleRegistry::new();
        let id = reg.insert(PathHandle::ready_empty());
        assert!(reg.entries.contains_key(&id));
        reg.entries.remove(&id);
        assert!(!reg.entries.contains_key(&id));
    }

    #[test]
    fn ffi_find_path_writes_waypoints() {
        let mut world = setup_world_with_navmesh();
        set_world_ptr(&mut world as *mut World);

        let mut waypoints = [FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }; 32];
        let mut count: u32 = 0;
        let mut is_complete: u8 = 0;
        let mut total_length: f32 = 0.0;
        let written = unsafe {
            acacia_nav_find_path(
                ffi_vec3(0.5, 0.0, 0.5),
                ffi_vec3(8.5, 0.0, 8.5),
                0,
                waypoints.as_mut_ptr(),
                waypoints.len() as u32,
                &mut count as *mut u32,
                &mut is_complete as *mut u8,
                &mut total_length as *mut f32,
            )
        };
        assert!(
            written >= 2,
            "expected at least two waypoints, got {}",
            written
        );
        assert_eq!(count, written as u32);
        assert_ne!(is_complete, 0);
        assert!(total_length > 0.0);
        for wp in &waypoints[..written as usize] {
            assert!(wp.y.abs() < 1e-4, "waypoint off plane: {wp:?}");
        }

        clear_world_ptr();
    }

    #[test]
    fn ffi_find_path_with_small_buffer_returns_truncation_code() {
        let mut world = setup_world_with_navmesh();
        set_world_ptr(&mut world as *mut World);

        let mut waypoints = [FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }; 1];
        let mut count: u32 = 0;
        let written = unsafe {
            acacia_nav_find_path(
                ffi_vec3(0.5, 0.0, 0.5),
                ffi_vec3(8.5, 0.0, 8.5),
                0,
                waypoints.as_mut_ptr(),
                waypoints.len() as u32,
                &mut count as *mut u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(written, TRUNCATED);
        assert!(
            count >= 2,
            "expected total waypoint count >= 2, got {}",
            count
        );

        clear_world_ptr();
    }

    #[test]
    fn ffi_find_path_no_world_returns_error() {
        clear_world_ptr();
        let mut count: u32 = 0;
        let written = unsafe {
            acacia_nav_find_path(
                ffi_vec3(0.0, 0.0, 0.0),
                ffi_vec3(1.0, 0.0, 1.0),
                0,
                std::ptr::null_mut(),
                0,
                &mut count as *mut u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(written, ERROR_NO_WORLD);
    }

    #[test]
    fn ffi_find_path_async_handle_resolves() {
        let mut world = setup_world_with_navmesh();
        set_world_ptr(&mut world as *mut World);

        let handle =
            acacia_nav_find_path_async(ffi_vec3(0.5, 0.0, 0.5), ffi_vec3(8.5, 0.0, 8.5), 0);
        assert_ne!(handle, 0);

        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if acacia_nav_path_handle_is_complete(handle) {
                break;
            }
            if Instant::now() >= deadline {
                acacia_nav_path_handle_destroy(handle);
                clear_world_ptr();
                panic!("async handle did not resolve in 5s");
            }
            std::thread::sleep(Duration::from_millis(5));
        }

        let mut waypoints = [FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }; 32];
        let mut count: u32 = 0;
        let mut is_complete: u8 = 0;
        let mut total_length: f32 = 0.0;
        let written = unsafe {
            acacia_nav_path_handle_try_take(
                handle,
                waypoints.as_mut_ptr(),
                waypoints.len() as u32,
                &mut count as *mut u32,
                &mut is_complete as *mut u8,
                &mut total_length as *mut f32,
            )
        };
        assert!(
            written >= 2,
            "expected at least two waypoints from async, got {}",
            written
        );
        assert_eq!(count, written as u32);
        assert_ne!(is_complete, 0);
        assert!(total_length > 0.0);

        // Subsequent try_take on a completed handle is idempotent: it returns
        // the same data with TRUNCATED for a zero-capacity probe.
        let mut probe_count: u32 = 0;
        let probe = unsafe {
            acacia_nav_path_handle_try_take(
                handle,
                std::ptr::null_mut(),
                0,
                &mut probe_count as *mut u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        // probe.= TRUNCATED if count > capacity (which it is: count > 0, cap=0)
        assert_eq!(probe, TRUNCATED);
        assert_eq!(probe_count as i32, written);

        acacia_nav_path_handle_destroy(handle);
        clear_world_ptr();
    }

    #[test]
    fn ffi_path_handle_invalid_id_returns_error() {
        clear_world_ptr();
        assert!(!acacia_nav_path_handle_is_complete(0));
        let r = unsafe {
            acacia_nav_path_handle_try_take(
                0,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(r, ERROR_INVALID_HANDLE);
        // Destroy on unknown id is a no-op.
        acacia_nav_path_handle_destroy(99_999_999);
    }

    #[test]
    fn ffi_sample_position_returns_hit() {
        let mut world = setup_world_with_navmesh();
        set_world_ptr(&mut world as *mut World);

        let mut hit = FfiNavMeshHit {
            position: ffi_vec3(0.0, 0.0, 0.0),
            normal: ffi_vec3(0.0, 0.0, 0.0),
            distance: 0.0,
            polygon_index: 0,
            area: 0,
        };
        let ok = unsafe {
            acacia_nav_sample_position(
                ffi_vec3(2.0, 0.5, 2.0),
                2.0,
                0,
                &mut hit as *mut FfiNavMeshHit,
            )
        };
        assert_eq!(ok, FFI_TRUE);
        assert!(hit.position.y.abs() < 1e-3);

        clear_world_ptr();
    }

    #[test]
    fn ffi_sample_position_null_returns_false() {
        let mut world = setup_world_with_navmesh();
        set_world_ptr(&mut world as *mut World);

        let ok = unsafe {
            acacia_nav_sample_position(ffi_vec3(0.0, 0.0, 0.0), 2.0, 0, std::ptr::null_mut())
        };
        assert_eq!(ok, FFI_ERROR);

        clear_world_ptr();
    }

    #[test]
    fn ffi_set_get_area_cost_roundtrips() {
        let mut world = setup_world_with_navmesh();
        set_world_ptr(&mut world as *mut World);

        let status = acacia_nav_set_area_cost(0, 3, 0.5);
        assert_eq!(status, StatusCode::Ok);
        let cost = acacia_nav_get_area_cost(0, 3);
        assert!((cost - 0.5).abs() < 1e-5, "got cost {cost}");

        clear_world_ptr();
    }

    #[test]
    fn ffi_is_reachable_within_navmesh_returns_true() {
        let mut world = setup_world_with_navmesh();
        set_world_ptr(&mut world as *mut World);

        let reachable =
            acacia_nav_is_reachable(ffi_vec3(0.5, 0.0, 0.5), ffi_vec3(8.5, 0.0, 8.5), 0);
        assert_eq!(reachable, FFI_TRUE);

        clear_world_ptr();
    }

    #[test]
    fn ffi_agent_set_destination_updates_state() {
        let mut world = World::new();
        world.register_component::<NavMeshAgent>("NavMeshAgent");
        let entity = world.spawn();
        world.add_component(entity, NavMeshAgent::default());
        set_world_ptr(&mut world as *mut World);

        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);
        let changed = acacia_nav_agent_set_destination(ffi_entity, ffi_vec3(3.0, 0.0, 4.0));
        assert_eq!(changed, FFI_TRUE);
        assert_eq!(acacia_nav_agent_path_pending(ffi_entity), FFI_TRUE);

        let mut dest = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let has_dest =
            unsafe { acacia_nav_agent_get_destination(ffi_entity, &mut dest as *mut FfiVec3) };
        assert_eq!(has_dest, FFI_TRUE);
        assert!((dest.x - 3.0).abs() < 1e-5);
        assert!((dest.z - 4.0).abs() < 1e-5);

        let reset = acacia_nav_agent_reset_path(ffi_entity);
        assert_eq!(reset, StatusCode::Ok);
        assert_eq!(acacia_nav_agent_path_pending(ffi_entity), FFI_FALSE);

        clear_world_ptr();
    }

    #[test]
    fn ffi_agent2d_destination_and_move_update_2d_state() {
        let mut world = World::new();
        world.register_component::<NavMeshAgent2D>("NavMeshAgent2D");
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        let entity = world.spawn();
        world.add_component(entity, NavMeshAgent2D::default());
        world.add_component(entity, LocalTransform2D::default());
        set_world_ptr(&mut world as *mut World);

        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);
        let changed = acacia_nav_agent2d_set_destination(ffi_entity, ffi_vec2(3.0, 4.0));
        assert_eq!(changed, FFI_TRUE);
        assert_eq!(acacia_nav_agent2d_path_pending(ffi_entity), FFI_TRUE);

        let mut dest = FfiVec2 { x: 0.0, y: 0.0 };
        let has_dest =
            unsafe { acacia_nav_agent2d_get_destination(ffi_entity, &mut dest as *mut FfiVec2) };
        assert_eq!(has_dest, FFI_TRUE);
        assert!((dest.x - 3.0).abs() < 1e-5);
        assert!((dest.y - 4.0).abs() < 1e-5);

        let moved = acacia_nav_agent2d_move(ffi_entity, ffi_vec2(1.0, -2.0));
        assert_eq!(moved, StatusCode::Ok);
        let local = world.get_component::<LocalTransform2D>(entity).unwrap();
        assert_eq!(local.position, Vec2::new(1.0, -2.0));

        let reset = acacia_nav_agent2d_reset_path(ffi_entity);
        assert_eq!(reset, StatusCode::Ok);
        assert_eq!(acacia_nav_agent2d_path_pending(ffi_entity), FFI_FALSE);

        clear_world_ptr();
    }

    #[test]
    fn ffi_agent_warp_clears_destination() {
        let mut world = World::new();
        world.register_component::<NavMeshAgent>("NavMeshAgent");
        let entity = world.spawn();
        world.add_component(entity, NavMeshAgent::default());
        set_world_ptr(&mut world as *mut World);

        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);
        acacia_nav_agent_set_destination(ffi_entity, ffi_vec3(3.0, 0.0, 4.0));
        let status = acacia_nav_agent_warp(ffi_entity, ffi_vec3(10.0, 0.0, 10.0));
        assert_eq!(status, StatusCode::Ok);
        let mut dest = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let has_dest =
            unsafe { acacia_nav_agent_get_destination(ffi_entity, &mut dest as *mut FfiVec3) };
        assert_eq!(has_dest, FFI_FALSE, "warp should clear destination");

        clear_world_ptr();
    }

    #[test]
    fn ffi_agent_no_component_returns_false_or_error() {
        let mut world = World::new();
        world.register_component::<NavMeshAgent>("NavMeshAgent");
        // Spawn an entity but do NOT attach a NavMeshAgent component to it.
        let entity = world.spawn();
        set_world_ptr(&mut world as *mut World);

        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);
        let changed = acacia_nav_agent_set_destination(ffi_entity, ffi_vec3(0.0, 0.0, 0.0));
        assert_eq!(changed, FFI_ERROR);
        let status = acacia_nav_agent_reset_path(ffi_entity);
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(acacia_nav_agent_has_path(ffi_entity), FFI_ERROR);
        assert_eq!(acacia_nav_agent_has_reached(ffi_entity), FFI_ERROR);
        assert_eq!(acacia_nav_agent_is_on_off_mesh_link(ffi_entity), FFI_ERROR);

        // Silence the unused import warning when we don't use acacia_entity_create.
        let _ = acacia_entity_create;

        clear_world_ptr();
    }

    #[test]
    fn ffi_layout_size_align() {
        // FfiNavMeshHit = 2*Vec3(12) + f32(4) + u32(4) + u32(4) = 36, align 4
        assert_eq!(std::mem::size_of::<FfiNavMeshHit>(), 36);
        assert_eq!(std::mem::align_of::<FfiNavMeshHit>(), 4);
    }

    #[test]
    fn ffi_bake_settings_layout() {
        // Must match the bindgen-generated struct on the C# side, 40 bytes
        // total with explicit padding bytes so the layout is identical
        // across alignment boundaries.
        assert_eq!(std::mem::size_of::<FfiNavMeshBakeSettings>(), 40);
        assert_eq!(std::mem::align_of::<FfiNavMeshBakeSettings>(), 4);
    }

    #[test]
    fn ffi_off_mesh_link_data_layout() {
        // 2*Vec3(12) + 4 padding bytes + f32(4) + u32(4) = 36, align 4
        assert_eq!(std::mem::size_of::<FfiOffMeshLinkData>(), 36);
        assert_eq!(std::mem::align_of::<FfiOffMeshLinkData>(), 4);
    }

    fn world_with_agent_at(position: Vec3) -> (World, Entity) {
        let mut world = World::new();
        world.register_component::<NavMeshAgent>("NavMeshAgent");
        world.register_component::<acacia_ecs::LocalTransform3D>("LocalTransform3D");
        let entity = world.spawn();
        world.add_component(entity, NavMeshAgent::default());
        world.add_component(
            entity,
            acacia_ecs::LocalTransform3D {
                position,
                rotation: glam::Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        (world, entity)
    }

    #[test]
    fn ffi_agent_move_offsets_local_transform_relative() {
        let (mut world, entity) = world_with_agent_at(Vec3::new(5.0, 0.0, 7.0));
        // Set a destination so we can verify Move() does NOT clear it.
        {
            let agent = world.get_component_mut::<NavMeshAgent>(entity).unwrap();
            agent.set_destination(Vec3::new(10.0, 0.0, 10.0));
        }
        set_world_ptr(&mut world as *mut World);
        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

        let status = acacia_nav_agent_move(ffi_entity, ffi_vec3(1.0, 0.0, 0.0));
        assert_eq!(status, StatusCode::Ok);

        let transform = world
            .get_component::<acacia_ecs::LocalTransform3D>(entity)
            .expect("entity has LocalTransform3D");
        assert!((transform.position.x - 6.0).abs() < 1e-5);
        assert!((transform.position.z - 7.0).abs() < 1e-5);
        let agent = world.get_component::<NavMeshAgent>(entity).unwrap();
        assert_eq!(
            agent.destination(),
            Some(Vec3::new(10.0, 0.0, 10.0)),
            "Move() must not clear the destination"
        );

        clear_world_ptr();
    }

    #[test]
    fn ffi_agent_get_desired_velocity_initial_is_zero() {
        let (mut world, entity) = world_with_agent_at(Vec3::ZERO);
        set_world_ptr(&mut world as *mut World);
        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

        let mut v = ffi_vec3(99.0, 99.0, 99.0);
        let ok =
            unsafe { acacia_nav_agent_get_desired_velocity(ffi_entity, &mut v as *mut FfiVec3) };
        assert_eq!(ok, FFI_TRUE);
        assert!(v.x.abs() < 1e-5 && v.y.abs() < 1e-5 && v.z.abs() < 1e-5);

        clear_world_ptr();
    }

    #[test]
    fn ffi_agent_current_off_mesh_link_when_absent_returns_false() {
        let (mut world, entity) = world_with_agent_at(Vec3::ZERO);
        set_world_ptr(&mut world as *mut World);
        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

        let mut data = FfiOffMeshLinkData {
            start: ffi_vec3(0.0, 0.0, 0.0),
            end: ffi_vec3(0.0, 0.0, 0.0),
            bidirectional: 0,
            area: 0,
            _pad0: 0,
            _pad1: 0,
            width: 0.0,
            tag_len: 0,
        };
        let ok = unsafe {
            acacia_nav_agent_get_current_off_mesh_link(
                ffi_entity,
                &mut data as *mut FfiOffMeshLinkData,
            )
        };
        assert_eq!(
            ok, FFI_FALSE,
            "agent without an active link should return false"
        );

        let tag_written = unsafe {
            acacia_nav_agent_get_current_off_mesh_link_tag(ffi_entity, std::ptr::null_mut(), 0)
        };
        assert_eq!(tag_written, 0, "no active link => zero tag bytes");

        clear_world_ptr();
    }

    #[test]
    fn ffi_agent_move_on_dead_entity_returns_entity_dead() {
        let mut world = World::new();
        world.register_component::<NavMeshAgent>("NavMeshAgent");
        world.register_component::<acacia_ecs::LocalTransform3D>("LocalTransform3D");
        let entity = world.spawn();
        world.despawn(entity);
        set_world_ptr(&mut world as *mut World);
        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

        let status = acacia_nav_agent_move(ffi_entity, ffi_vec3(1.0, 0.0, 0.0));
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn ffi_agent_move_without_navmesh_agent_returns_component_not_found() {
        let mut world = World::new();
        world.register_component::<NavMeshAgent>("NavMeshAgent");
        let entity = world.spawn();
        // No NavMeshAgent attached.
        set_world_ptr(&mut world as *mut World);
        let ffi_entity = FfiEntity((entity.generation() as u64) << 32 | entity.index() as u64);

        let status = acacia_nav_agent_move(ffi_entity, ffi_vec3(1.0, 0.0, 0.0));
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    fn default_ffi_bake_settings() -> FfiNavMeshBakeSettings {
        FfiNavMeshBakeSettings {
            cell_size: 1.0,
            cell_height: 0.2,
            min_region_area: 4,
            merge_region_area: 8,
            max_edge_length: 12.0,
            max_simplification_error: 1.3,
            max_verts_per_poly: 6,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            detail_sample_distance: 6.0,
            detail_sample_max_error: 1.0,
            two_sided_surfaces: 0,
            _pad3: 0,
            _pad4: 0,
            _pad5: 0,
        }
    }

    /// 64m x 64m flat quad with two triangles. Triangles are wound upward
    /// (+Y), so the bake sees a walkable surface.
    fn flat_quad_verts_indices() -> (Vec<FfiVec3>, Vec<u32>) {
        let s = 64.0;
        let verts = vec![
            FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            FfiVec3 {
                x: s,
                y: 0.0,
                z: 0.0,
            },
            FfiVec3 { x: s, y: 0.0, z: s },
            FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: s,
            },
        ];
        let indices: Vec<u32> = vec![0, 2, 1, 0, 3, 2];
        (verts, indices)
    }

    /// End-to-end exercise of the bake_tiled FFI iterator handle pattern:
    /// bake -> count -> get_tile -> copy_bytes -> destroy.
    #[test]
    fn ffi_bake_tiled_iterator_handle_round_trip() {
        let (verts, indices) = flat_quad_verts_indices();
        let handle = unsafe {
            acacia_nav_bake_tiled(
                verts.as_ptr(),
                verts.len() as u32,
                indices.as_ptr(),
                indices.len() as u32,
                default_ffi_bake_settings(),
                32.0,
                0,
            )
        };
        assert_ne!(handle, 0, "bake_tiled must return a non-zero handle");

        let count = acacia_nav_bake_tiled_count(handle);
        assert_eq!(
            count, 4,
            "64m x 64m at 32m must produce a 2x2 grid of tiles"
        );

        // Iterate each tile: read coord + byte length, then copy bytes,
        // and round-trip through read_tile to confirm the bytes are valid
        // ATIL envelopes.
        for i in 0..count {
            let mut x = i32::MIN;
            let mut z = i32::MIN;
            let mut byte_len: u32 = 0;
            let ok = unsafe {
                acacia_nav_bake_tiled_get_tile(
                    handle,
                    i as u32,
                    &mut x as *mut i32,
                    &mut z as *mut i32,
                    &mut byte_len as *mut u32,
                )
            };
            assert!(ok, "get_tile must succeed for valid index {}", i);
            assert!(byte_len > 0, "tile {} must have non-zero bytes", i);

            // Truncation check: zero-capacity buffer must return TRUNCATED.
            let trunc = unsafe {
                acacia_nav_bake_tiled_copy_bytes(handle, i as u32, std::ptr::null_mut(), 0)
            };
            assert_eq!(trunc, TRUNCATED, "zero-cap buffer must report truncation");

            let mut buf: Vec<u8> = vec![0; byte_len as usize];
            let written = unsafe {
                acacia_nav_bake_tiled_copy_bytes(handle, i as u32, buf.as_mut_ptr(), byte_len)
            };
            assert_eq!(
                written as u32, byte_len,
                "copy_bytes must write the full tile"
            );

            // Round-trip through read_tile.
            let tile = acacia_navigation::tiled::read_tile(&buf)
                .expect("FFI-produced tile bytes must decode");
            assert_eq!(tile.coord().x, x);
            assert_eq!(tile.coord().z, z);
            assert!(tile.polygon_count() > 0);
        }

        // Out-of-range index must report failure.
        let bad = unsafe {
            acacia_nav_bake_tiled_get_tile(
                handle,
                count as u32 + 1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert!(!bad, "out-of-range index must return false");

        // Destroy the handle; second destroy is a no-op.
        assert!(acacia_nav_bake_tiled_destroy(handle));
        assert!(!acacia_nav_bake_tiled_destroy(handle));

        // Subsequent calls on the destroyed handle must report errors.
        assert_eq!(acacia_nav_bake_tiled_count(handle), -1);
    }

    #[test]
    fn ffi_bake_tiled_rejects_empty_input() {
        let handle = unsafe {
            acacia_nav_bake_tiled(
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                default_ffi_bake_settings(),
                32.0,
                0,
            )
        };
        assert_eq!(handle, 0, "empty input must return 0 handle");
    }

    #[test]
    fn ffi_bake_tiled_rejects_bad_tile_size() {
        let (verts, indices) = flat_quad_verts_indices();
        for bad_size in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            let h = unsafe {
                acacia_nav_bake_tiled(
                    verts.as_ptr(),
                    verts.len() as u32,
                    indices.as_ptr(),
                    indices.len() as u32,
                    default_ffi_bake_settings(),
                    bad_size,
                    0,
                )
            };
            assert_eq!(h, 0, "tile_size {} must return 0", bad_size);
        }
    }

    #[test]
    fn ffi_bake_tiled_count_invalid_handle_returns_minus_one() {
        assert_eq!(acacia_nav_bake_tiled_count(0), -1);
        assert_eq!(acacia_nav_bake_tiled_count(u64::MAX), -1);
    }

    #[test]
    fn ffi_bake_tiled_destroy_invalid_handle_is_safe() {
        assert!(!acacia_nav_bake_tiled_destroy(0));
        assert!(!acacia_nav_bake_tiled_destroy(u64::MAX));
    }
}
