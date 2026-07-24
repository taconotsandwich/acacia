use acacia_ecs::LocalTransform2D;
use acacia_navigation::NavMeshAgent2D;

use super::*;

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
///
/// # Safety
///
/// `out` must point to a writable `FfiVec2`.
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
///
/// # Safety
///
/// `out` must point to a writable `FfiVec2`.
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
///
/// # Safety
///
/// `out` must point to a writable `FfiVec2`.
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
///
/// # Safety
///
/// When non-null, `out_waypoints` must point to at least `out_capacity`
/// writable `FfiVec2` slots, and each of `out_count`, `out_is_complete`, and
/// `out_total_length` must point to a writable value of its type.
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
