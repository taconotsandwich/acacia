use acacia_ecs::Transform2D;
use acacia_navigation_ffi::query::{
    agent_move, agent_mutate, agent_set_destination, read_agent_bool, read_agent_f32, read_agent_option,
    read_agent_out, read_agent_path,
};
use acacia_navigation2d::NavMeshAgent2D;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};
use glam::Vec2;

const MISSING_AGENT: &str = "entity has no NavMeshAgent2D";

pub(crate) fn vec2_from_ffi(v: FfiVec2) -> Vec2 {
    Vec2::new(v.x, v.y)
}

pub(crate) fn vec2_to_ffi(v: Vec2) -> FfiVec2 {
    FfiVec2 { x: v.x, y: v.y }
}

/// Set the destination for an entity's NavMeshAgent2D. Returns true if the
/// destination changed.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_set_destination(entity: FfiEntity, target: FfiVec2) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        agent_set_destination::<NavMeshAgent2D>(entity, MISSING_AGENT, |agent| {
            agent.set_destination(vec2_from_ffi(target))
        })
    })
}

/// Cancel the active path on the entity's NavMeshAgent2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_reset_path(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        agent_mutate::<NavMeshAgent2D>(entity, MISSING_AGENT, NavMeshAgent2D::reset_path)
    })
}

/// Move the entity by a relative 2D offset without touching destination state.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_move_by(entity: FfiEntity, offset: FfiVec2) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let off = vec2_from_ffi(offset);
        agent_move::<NavMeshAgent2D, Transform2D>(entity, MISSING_AGENT, "entity has no Transform2D", |local| {
            local.position += off;
        })
    })
}

/// Teleport the entity's NavMeshAgent2D and invalidate its cached path.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_warp(entity: FfiEntity, position: FfiVec2) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        agent_mutate::<NavMeshAgent2D>(entity, MISSING_AGENT, |agent| agent.warp(vec2_from_ffi(position)))
    })
}

/// Read the current velocity of the entity's NavMeshAgent2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_get_velocity(entity: FfiEntity, out: Out<'_, FfiVec2>) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read_agent_out::<NavMeshAgent2D, _>(entity, out, MISSING_AGENT, |agent| vec2_to_ffi(agent.velocity()))
    })
}

/// Read the pre-RVO preferred velocity of the entity's NavMeshAgent2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_get_desired_velocity(entity: FfiEntity, out: Out<'_, FfiVec2>) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read_agent_out::<NavMeshAgent2D, _>(entity, out, MISSING_AGENT, |agent| {
            vec2_to_ffi(agent.desired_velocity())
        })
    })
}

/// Whether the entity's NavMeshAgent2D currently has a computed path.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_has_path(entity: FfiEntity) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read_agent_bool::<NavMeshAgent2D>(entity, MISSING_AGENT, NavMeshAgent2D::has_path)
    })
}

/// Whether NavMeshAgent2D has a destination but no computed path yet.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_path_pending(entity: FfiEntity) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read_agent_bool::<NavMeshAgent2D>(entity, MISSING_AGENT, NavMeshAgent2D::path_pending)
    })
}

/// Whether the entity's NavMeshAgent2D has reached its destination.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_has_reached(entity: FfiEntity) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read_agent_bool::<NavMeshAgent2D>(entity, MISSING_AGENT, NavMeshAgent2D::has_reached_destination)
    })
}

/// Read the destination of the entity's NavMeshAgent2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_get_destination(entity: FfiEntity, out: Out<'_, FfiVec2>) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read_agent_option::<NavMeshAgent2D, _>(entity, out, "out", MISSING_AGENT, |agent| {
            agent.destination().map(vec2_to_ffi)
        })
    })
}

/// Read the navmesh generation observed when the agent's cached path was computed.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_get_path_generation(entity: FfiEntity, out: Out<'_, u32>) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read_agent_out::<NavMeshAgent2D, _>(entity, out, MISSING_AGENT, NavMeshAgent2D::path_generation)
    })
}

/// Distance from the next waypoint through the remaining path.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent2d_remaining_distance(entity: FfiEntity) -> f32 {
    acacia_scripting_core::abi::guard(|| {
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
    acacia_scripting_core::abi::guard(|| {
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
