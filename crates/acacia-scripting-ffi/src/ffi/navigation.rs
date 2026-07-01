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
#[path = "navigation/tests.rs"]
mod tests;
