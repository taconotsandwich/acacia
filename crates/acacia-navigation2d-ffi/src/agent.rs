use acacia_core::{Entity, Vector2};
use acacia_ecs::Transform2D;
use acacia_ffi_abi::{ArgError, In, Out};
use acacia_navigation_ffi::component::{FfiNavMeshAgent, read_settings, write_settings};
use acacia_navigation_ffi::query::{
    agent_move, agent_mutate, agent_set_destination, read_agent_bool, read_agent_f32, read_agent_option,
    read_agent_out, read_agent_path,
};
use acacia_navigation_ffi::status::ffi_bool;
use acacia_navigation2d::{NavMeshAgent2D, engine};
use acacia_scripting_core::checked_write::read_component_with;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::ffi::transform2d::local::{acacia_transform2d_get, acacia_transform2d_teleport};
use acacia_scripting_core::{FfiEntity, FfiTransform2D, FfiVec2, StatusCode, report};

const MISSING_AGENT: &str = "entity has no NavMeshAgent2D";
const AGENT_OVERLAY_KEY: &str = "NavMeshAgent2D";

acacia_navigation_ffi::nav_agent_settings!(NavMeshAgent2D);

pub(crate) fn vec2_from_ffi(v: FfiVec2) -> Vector2 {
    Vector2::new(v.x, v.y)
}

pub(crate) fn vec2_to_ffi(v: Vector2) -> FfiVec2 {
    FfiVec2 { x: v.x, y: v.y }
}

/// Copy the settings of the entity's NavMeshAgent2D into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_get(entity: FfiEntity, out: Out<'_, FfiNavMeshAgent>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_settings(entity, AGENT_OVERLAY_KEY, MISSING_AGENT, out, agent_to_ffi))
}

/// Overwrite the settings of the entity's NavMeshAgent2D, or change nothing when one
/// of them is out of its range. Its destination and path stay.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_set(entity: FfiEntity, data: In<'_, FfiNavMeshAgent>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_settings(entity, AGENT_OVERLAY_KEY, MISSING_AGENT, data, write_agent))
}

/// Set the destination for an entity's NavMeshAgent2D. Returns true if the
/// destination changed.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_set_destination(entity: FfiEntity, target: FfiVec2) -> u8 {
    acacia_ffi_abi::guard(|| {
        agent_set_destination::<NavMeshAgent2D>(entity, MISSING_AGENT, |agent| {
            agent.set_destination(vec2_from_ffi(target))
        })
    })
}

/// Cancel the active path on the entity's NavMeshAgent2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_reset_path(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        agent_mutate::<NavMeshAgent2D>(entity, AGENT_OVERLAY_KEY, MISSING_AGENT, NavMeshAgent2D::reset_path)
    })
}

/// Move the entity by a relative 2D offset without touching destination state.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_move_by(entity: FfiEntity, offset: FfiVec2) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let off = vec2_from_ffi(offset);
        agent_move::<NavMeshAgent2D, Transform2D>(entity, MISSING_AGENT, "entity has no Transform2D", |local| {
            local.set_local_position(local.local_position() + off);
        })
    })
}

/// Teleport the entity's NavMeshAgent2D to the walkable point nearest to `position`
/// and clear its path and speed. `out_warped` gets 1, or 0 when nothing
/// walkable is near and the agent stays where it is.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_warp(entity: FfiEntity, position: FfiVec2, out_warped: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_warped.is_null() {
            return report("out_warped", ArgError::Null { len: None });
        }
        match warp(entity, vec2_from_ffi(position)) {
            Ok(warped) => {
                out_warped.write(ffi_bool(warped));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Moves the node through the script teleport and stops the agent with a
/// component write, so both follow the order of the script's other writes.
fn warp(entity: FfiEntity, position: Vector2) -> Result<bool, StatusCode> {
    if !position.is_finite() {
        set_last_error("position must contain only finite values");
        return Err(StatusCode::InvalidArgument);
    }
    let node = Entity::from(entity);
    let agent_type_id = read_component_with(node, AGENT_OVERLAY_KEY, MISSING_AGENT, NavMeshAgent2D::agent_type_id)?;
    let mut local = FfiTransform2D {
        position: vec2_to_ffi(Vector2::ZERO),
        rotation: 0.0,
        scale: vec2_to_ffi(Vector2::ONE),
    };
    match acacia_transform2d_get(entity, Out::from(&mut local)) {
        StatusCode::Ok | StatusCode::ComponentNotFound => {}
        status => return Err(status),
    }
    let pose = Transform2D::identity()
        .with_local_position(vec2_from_ffi(local.position))
        .with_local_rotation(local.rotation)
        .with_local_scale(vec2_from_ffi(local.scale));
    let Some(pose) = read_world(|world| engine::warp_pose(world, node, agent_type_id, pose, position)).flatten() else {
        return Ok(false);
    };
    local.position = vec2_to_ffi(pose.local_position());
    match acacia_transform2d_teleport(entity, Some(&local)) {
        StatusCode::Ok => {}
        status => return Err(status),
    }
    match agent_mutate::<NavMeshAgent2D>(entity, AGENT_OVERLAY_KEY, MISSING_AGENT, engine::stop_after_warp) {
        StatusCode::Ok => Ok(true),
        status => Err(status),
    }
}

/// Read the current velocity of the entity's NavMeshAgent2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_get_velocity(entity: FfiEntity, out: Out<'_, FfiVec2>) -> u8 {
    acacia_ffi_abi::guard(|| {
        read_agent_out::<NavMeshAgent2D, _>(entity, out, MISSING_AGENT, |agent| vec2_to_ffi(agent.velocity()))
    })
}

/// Read the pre-RVO preferred velocity of the entity's NavMeshAgent2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_get_desired_velocity(entity: FfiEntity, out: Out<'_, FfiVec2>) -> u8 {
    acacia_ffi_abi::guard(|| {
        read_agent_out::<NavMeshAgent2D, _>(entity, out, MISSING_AGENT, |agent| {
            vec2_to_ffi(agent.desired_velocity())
        })
    })
}

/// Whether the entity's NavMeshAgent2D currently has a computed path.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_has_path(entity: FfiEntity) -> u8 {
    acacia_ffi_abi::guard(|| read_agent_bool::<NavMeshAgent2D>(entity, MISSING_AGENT, NavMeshAgent2D::has_path))
}

/// Whether NavMeshAgent2D has a destination but no computed path yet.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_path_pending(entity: FfiEntity) -> u8 {
    acacia_ffi_abi::guard(|| read_agent_bool::<NavMeshAgent2D>(entity, MISSING_AGENT, NavMeshAgent2D::path_pending))
}

/// Whether the entity's NavMeshAgent2D has reached its destination.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_has_reached(entity: FfiEntity) -> u8 {
    acacia_ffi_abi::guard(|| {
        read_agent_bool::<NavMeshAgent2D>(entity, MISSING_AGENT, NavMeshAgent2D::has_reached_destination)
    })
}

/// Read the destination of the entity's NavMeshAgent2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_get_destination(entity: FfiEntity, out: Out<'_, FfiVec2>) -> u8 {
    acacia_ffi_abi::guard(|| {
        read_agent_option::<NavMeshAgent2D, _>(entity, out, "out", MISSING_AGENT, |agent| {
            agent.destination().map(vec2_to_ffi)
        })
    })
}

/// Read the navmesh generation observed when the agent's cached path was computed.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_get_path_generation(entity: FfiEntity, out: Out<'_, u32>) -> u8 {
    acacia_ffi_abi::guard(|| {
        read_agent_out::<NavMeshAgent2D, _>(entity, out, MISSING_AGENT, NavMeshAgent2D::path_generation)
    })
}

/// Distance from the next waypoint through the remaining path.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_remaining_distance(entity: FfiEntity) -> f32 {
    acacia_ffi_abi::guard(|| {
        read_agent_f32::<NavMeshAgent2D>(entity, MISSING_AGENT, NavMeshAgent2D::remaining_distance)
    })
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `out_waypoints` addresses `out_capacity` writable slots, or is null.
        unsafe {
            read_agent_path::<NavMeshAgent2D, _, _>(
                entity,
                out_waypoints,
                out_capacity,
                out_count,
                out_is_complete,
                out_total_length,
                |agent| agent.path().clone(),
                vec2_to_ffi,
            )
        }
    })
}
