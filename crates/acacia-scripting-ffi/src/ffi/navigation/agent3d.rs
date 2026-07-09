use acacia_ecs::LocalTransform3D;
use acacia_navigation::NavMeshAgent;

use super::*;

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
