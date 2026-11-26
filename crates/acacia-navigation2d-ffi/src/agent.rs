use std::mem::MaybeUninit;

use acacia_core::Entity;
use acacia_ecs::LocalTransform2D;
use acacia_navigation2d::{NavMeshAgent2D, NavPath2D};
use acacia_scripting_core::abi::{ArgError, Out, query_out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{
    read_world as with_world, write_component_or_report, write_world as with_world_mut,
};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode, report};
use glam::Vec2;

use crate::status::{
    ERROR_INVALID_ARG, ERROR_NO_WORLD, FFI_ERROR, FFI_FALSE, FFI_TRUE, TRUNCATED, ffi_bool,
};

fn entity_or_default(ffi: FfiEntity) -> Entity {
    Entity::from(ffi)
}

pub(crate) fn vec2_from_ffi(v: FfiVec2) -> Vec2 {
    Vec2::new(v.x, v.y)
}

pub(crate) fn vec2_to_ffi(v: Vec2) -> FfiVec2 {
    FfiVec2 { x: v.x, y: v.y }
}

/// Copy what fits of `path` into `out_waypoints` and record its totals.
///
/// Returns the point count, or `TRUNCATED` when the path has more points than
/// `capacity`. `out_count` receives the full point count either way, so the
/// caller can grow the buffer and retry.
pub(crate) fn write_path2d_into_buffer(
    path: &NavPath2D,
    out_waypoints: &mut [MaybeUninit<FfiVec2>],
    capacity: u32,
    out_count: Out<'_, u32>,
    out_is_complete: Out<'_, u8>,
    out_total_length: Out<'_, f32>,
) -> i32 {
    let waypoints = path.waypoints();
    for (slot, &point) in out_waypoints.iter_mut().zip(waypoints) {
        slot.write(vec2_to_ffi(point));
    }
    out_count.write(waypoints.len() as u32);
    out_is_complete.write(path.is_complete() as u8);
    out_total_length.write(path.total_length());
    if waypoints.len() > capacity as usize {
        return TRUNCATED;
    }
    waypoints.len() as i32
}

/// Set the destination for an entity's NavMeshAgent2D. Returns true if the
/// destination changed.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_set_destination(entity: FfiEntity, target: FfiVec2) -> u8 {
    let e = entity_or_default(entity);
    write_component_or_report::<NavMeshAgent2D, _>(e, "entity has no NavMeshAgent2D", |agent| {
        ffi_bool(agent.set_destination(vec2_from_ffi(target)))
    })
    .unwrap_or(FFI_ERROR)
}

/// Cancel the active path on the entity's NavMeshAgent2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_reset_path(entity: FfiEntity) -> StatusCode {
    let e = entity_or_default(entity);
    write_component_or_report::<NavMeshAgent2D, _>(e, "entity has no NavMeshAgent2D", |agent| {
        agent.reset_path();
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

/// Move the entity by a relative 2D offset without touching destination state.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_warp(entity: FfiEntity, position: FfiVec2) -> StatusCode {
    let e = entity_or_default(entity);
    write_component_or_report::<NavMeshAgent2D, _>(e, "entity has no NavMeshAgent2D", |agent| {
        agent.warp(vec2_from_ffi(position));
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

/// Read the current velocity of the entity's NavMeshAgent2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_get_velocity(entity: FfiEntity, out: Out<'_, FfiVec2>) -> u8 {
    if out.is_null() {
        report("out", ArgError::Null { len: None });
        return FFI_ERROR;
    }
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent2D>(e)
            .map(|agent| agent.velocity())
    }) {
        Some(Some(v)) => {
            out.write(vec2_to_ffi(v));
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_get_desired_velocity(
    entity: FfiEntity,
    out: Out<'_, FfiVec2>,
) -> u8 {
    if out.is_null() {
        report("out", ArgError::Null { len: None });
        return FFI_ERROR;
    }
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent2D>(e)
            .map(|agent| agent.desired_velocity())
    }) {
        Some(Some(v)) => {
            out.write(vec2_to_ffi(v));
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_get_destination(
    entity: FfiEntity,
    out: Out<'_, FfiVec2>,
) -> u8 {
    if out.is_null() {
        report("out", ArgError::Null { len: None });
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
            out.write(vec2_to_ffi(d));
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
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
/// `out_waypoints` points to `out_capacity` writable `FfiVec2` slots, or is
/// null to ask only for the counts.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_agent2d_get_path(
    entity: FfiEntity,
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
    let e = entity_or_default(entity);
    let path_owned = with_world(|world| {
        world
            .get_component::<NavMeshAgent2D>(e)
            .map(|agent| agent.path().clone())
    });
    match path_owned {
        Some(Some(path)) => write_path2d_into_buffer(
            &path,
            out_waypoints,
            out_capacity,
            out_count,
            out_is_complete,
            out_total_length,
        ),
        Some(None) => ERROR_INVALID_ARG,
        None => ERROR_NO_WORLD,
    }
}
