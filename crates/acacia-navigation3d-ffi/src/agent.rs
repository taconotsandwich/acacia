use acacia_core::{Entity, Vector3};
use acacia_ecs::Transform3D;
use acacia_ffi_abi::{ArgError, In, Out, copy_truncating, query_out_slice};
use acacia_navigation_ffi::component::{FfiNavMeshAgent, read_settings, write_settings};
use acacia_navigation_ffi::query::{
    agent_move, agent_mutate, agent_set_destination, read_agent_bool, read_agent_f32, read_agent_option,
    read_agent_out, read_agent_path,
};
use acacia_navigation_ffi::status::{ERROR_INVALID_ARG, ERROR_NO_WORLD, TRUNCATED, ffi_bool};
use acacia_navigation3d::{NavMeshAgent3D, engine};
use acacia_scripting_core::checked_write::read_component_with;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::ffi::transform3d::local::{acacia_transform3d_get, acacia_transform3d_teleport};
use acacia_scripting_core::{FfiEntity, FfiQuat, FfiTransform3D, FfiVec3, StatusCode, report};

use crate::off_mesh_link::link_to_ffi;

const MISSING_AGENT: &str = "entity has no NavMeshAgent3D";
const AGENT_OVERLAY_KEY: &str = "NavMeshAgent3D";

acacia_navigation_ffi::nav_agent_settings!(NavMeshAgent3D);

pub(crate) fn vec3_from_ffi(v: FfiVec3) -> Vector3 {
    Vector3::new(v.x, v.y, v.z)
}

pub(crate) fn vec3_to_ffi(v: Vector3) -> FfiVec3 {
    FfiVec3 { x: v.x, y: v.y, z: v.z }
}

/// FFI-safe view of an off-mesh link an agent is currently traversing.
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

/// Copy the settings of the entity's NavMeshAgent3D into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_get(entity: FfiEntity, out: Out<'_, FfiNavMeshAgent>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_settings(entity, AGENT_OVERLAY_KEY, MISSING_AGENT, out, agent_to_ffi))
}

/// Overwrite the settings of the entity's NavMeshAgent3D, or change nothing when one
/// of them is out of its range. Its destination and path stay.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_set(entity: FfiEntity, data: In<'_, FfiNavMeshAgent>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_settings(entity, AGENT_OVERLAY_KEY, MISSING_AGENT, data, write_agent))
}

/// Set the destination for an entity's NavMeshAgent3D. Returns true if the
/// destination changed.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_set_destination(entity: FfiEntity, target: FfiVec3) -> u8 {
    acacia_ffi_abi::guard(|| {
        agent_set_destination::<NavMeshAgent3D>(entity, MISSING_AGENT, |agent| {
            agent.set_destination(vec3_from_ffi(target))
        })
    })
}

/// Cancel the active path on the entity's NavMeshAgent3D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_reset_path(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        agent_mutate::<NavMeshAgent3D>(entity, AGENT_OVERLAY_KEY, MISSING_AGENT, NavMeshAgent3D::reset_path)
    })
}

/// Move the entity by a relative offset without touching its destination or cached path.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_move_by(entity: FfiEntity, offset: FfiVec3) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let off = vec3_from_ffi(offset);
        agent_move::<NavMeshAgent3D, Transform3D>(entity, MISSING_AGENT, "entity has no Transform3D", |local| {
            local.set_local_position(local.local_position() + off);
        })
    })
}

/// Teleport the entity's NavMeshAgent3D to the walkable point nearest to `position`
/// and clear its path and speed. `out_warped` gets 1, or 0 when nothing
/// walkable is near and the agent stays where it is.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_warp(entity: FfiEntity, position: FfiVec3, out_warped: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_warped.is_null() {
            return report("out_warped", ArgError::Null { len: None });
        }
        match warp(entity, vec3_from_ffi(position)) {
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
fn warp(entity: FfiEntity, position: Vector3) -> Result<bool, StatusCode> {
    if !position.is_finite() {
        set_last_error("position must contain only finite values");
        return Err(StatusCode::InvalidArgument);
    }
    let node = Entity::from(entity);
    let agent_type_id = read_component_with(node, AGENT_OVERLAY_KEY, MISSING_AGENT, NavMeshAgent3D::agent_type_id)?;
    let mut local = FfiTransform3D {
        position: vec3_to_ffi(Vector3::ZERO),
        rotation: FfiQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        scale: vec3_to_ffi(Vector3::ONE),
    };
    match acacia_transform3d_get(entity, Out::from(&mut local)) {
        StatusCode::Ok | StatusCode::ComponentNotFound => {}
        status => return Err(status),
    }
    let pose = Transform3D::from(local);
    let Some(pose) = read_world(|world| engine::warp_pose(world, node, agent_type_id, pose, position)).flatten() else {
        return Ok(false);
    };
    local.position = vec3_to_ffi(pose.local_position());
    match acacia_transform3d_teleport(entity, Some(&local)) {
        StatusCode::Ok => {}
        status => return Err(status),
    }
    match agent_mutate::<NavMeshAgent3D>(entity, AGENT_OVERLAY_KEY, MISSING_AGENT, engine::stop_after_warp) {
        StatusCode::Ok => Ok(true),
        status => Err(status),
    }
}

/// Mark the active off-mesh link traversal complete on the entity's NavMeshAgent3D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_complete_off_mesh_link(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        agent_mutate::<NavMeshAgent3D>(
            entity,
            AGENT_OVERLAY_KEY,
            MISSING_AGENT,
            NavMeshAgent3D::complete_off_mesh_link,
        )
    })
}

/// Read the current velocity of the entity's NavMeshAgent3D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_get_velocity(entity: FfiEntity, out: Out<'_, FfiVec3>) -> u8 {
    acacia_ffi_abi::guard(|| {
        read_agent_out::<NavMeshAgent3D, _>(entity, out, MISSING_AGENT, |agent| vec3_to_ffi(agent.velocity()))
    })
}

/// Read the pre-RVO preferred velocity of the entity's NavMeshAgent3D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_get_desired_velocity(entity: FfiEntity, out: Out<'_, FfiVec3>) -> u8 {
    acacia_ffi_abi::guard(|| {
        read_agent_out::<NavMeshAgent3D, _>(entity, out, MISSING_AGENT, |agent| {
            vec3_to_ffi(agent.desired_velocity())
        })
    })
}

/// Whether the entity's NavMeshAgent3D currently has a computed path.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_has_path(entity: FfiEntity) -> u8 {
    acacia_ffi_abi::guard(|| read_agent_bool::<NavMeshAgent3D>(entity, MISSING_AGENT, NavMeshAgent3D::has_path))
}

/// Whether the entity's NavMeshAgent3D has an active destination but no path computed yet.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_path_pending(entity: FfiEntity) -> u8 {
    acacia_ffi_abi::guard(|| read_agent_bool::<NavMeshAgent3D>(entity, MISSING_AGENT, NavMeshAgent3D::path_pending))
}

/// Whether the entity's NavMeshAgent3D is currently paused at an off-mesh link.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_is_on_off_mesh_link(entity: FfiEntity) -> u8 {
    acacia_ffi_abi::guard(|| {
        read_agent_bool::<NavMeshAgent3D>(entity, MISSING_AGENT, NavMeshAgent3D::is_on_off_mesh_link)
    })
}

/// Read the entity's currently-active off-mesh link descriptor.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_get_current_off_mesh_link(
    entity: FfiEntity,
    out_data: Out<'_, FfiOffMeshLinkData>,
) -> u8 {
    acacia_ffi_abi::guard(|| {
        read_agent_option::<NavMeshAgent3D, _>(entity, out_data, "out_data", MISSING_AGENT, |agent| {
            agent.current_off_mesh_link().map(link_to_ffi)
        })
    })
}

/// Copy the UTF-8 tag bytes of the entity's active off-mesh link into `out_tag`.
///
/// # Safety
///
/// `out_tag` points to `out_capacity` writable bytes, or is null to ask only
/// for the tag length.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_agent3d_get_current_off_mesh_link_tag(
    entity: FfiEntity,
    out_tag: *mut u8,
    out_capacity: u32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_tag` as `out_capacity` writable bytes, or null.
        let out_tag = match unsafe { query_out_slice(out_tag, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_tag", err);
                return ERROR_INVALID_ARG;
            }
        };
        let e = Entity::from(entity);
        let tag = read_world(|world| {
            world
                .get_component::<NavMeshAgent3D>(e)
                .map(|agent| agent.current_off_mesh_link().map(|l| l.tag().to_string()))
        });
        let tag = match tag {
            Some(Some(Some(t))) => t,
            Some(Some(None)) => return 0,
            Some(None) => {
                set_last_error(MISSING_AGENT);
                return ERROR_INVALID_ARG;
            }
            None => {
                set_last_error("no world pointer set");
                return ERROR_NO_WORLD;
            }
        };
        if tag.len() > out_capacity as usize {
            return TRUNCATED;
        }
        copy_truncating(out_tag, tag.as_bytes()).required as i32
    })
}

/// Whether the entity's NavMeshAgent3D has reached its destination.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_has_reached(entity: FfiEntity) -> u8 {
    acacia_ffi_abi::guard(|| {
        read_agent_bool::<NavMeshAgent3D>(entity, MISSING_AGENT, NavMeshAgent3D::has_reached_destination)
    })
}

/// Read the destination of the entity's NavMeshAgent3D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_get_destination(entity: FfiEntity, out: Out<'_, FfiVec3>) -> u8 {
    acacia_ffi_abi::guard(|| {
        read_agent_option::<NavMeshAgent3D, _>(entity, out, "out", MISSING_AGENT, |agent| {
            agent.destination().map(vec3_to_ffi)
        })
    })
}

/// Read the navmesh generation observed when the agent's cached path was computed.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_get_path_generation(entity: FfiEntity, out: Out<'_, u32>) -> u8 {
    acacia_ffi_abi::guard(|| {
        read_agent_out::<NavMeshAgent3D, _>(entity, out, MISSING_AGENT, NavMeshAgent3D::path_generation)
    })
}

/// Read the tiled-navmesh generation observed when the agent's cached path was computed.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_get_last_tiled_generation(entity: FfiEntity, out: Out<'_, u64>) -> u8 {
    acacia_ffi_abi::guard(|| {
        read_agent_out::<NavMeshAgent3D, _>(entity, out, MISSING_AGENT, NavMeshAgent3D::last_tiled_generation)
    })
}

/// Distance from the next waypoint through the remaining path on `NavMeshAgent3D`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_remaining_distance(entity: FfiEntity) -> f32 {
    acacia_ffi_abi::guard(|| {
        read_agent_f32::<NavMeshAgent3D>(entity, MISSING_AGENT, NavMeshAgent3D::remaining_distance)
    })
}

/// Copy the entity's NavMeshAgent3D path into the caller buffer.
///
/// # Safety
///
/// `out_waypoints` points to `out_capacity` writable `FfiVec3` slots, or is
/// null to ask only for the counts.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_agent3d_get_path(
    entity: FfiEntity,
    out_waypoints: *mut FfiVec3,
    out_capacity: u32,
    out_count: Out<'_, u32>,
    out_is_complete: Out<'_, u8>,
    out_total_length: Out<'_, f32>,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller ensures `out_waypoints` addresses `out_capacity` writable slots, or is null.
        unsafe {
            read_agent_path::<NavMeshAgent3D, _, _>(
                entity,
                out_waypoints,
                out_capacity,
                out_count,
                out_is_complete,
                out_total_length,
                |agent| agent.path().clone(),
                vec3_to_ffi,
            )
        }
    })
}
