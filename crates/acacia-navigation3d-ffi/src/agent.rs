use acacia_core::Entity;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::Transform3D;
use acacia_ffi_abi::{Out, copy_truncating, query_out_slice};
use acacia_navigation_ffi::query::{
    agent_move, agent_mutate, agent_set_destination, read_agent_bool, read_agent_f32, read_agent_option,
    read_agent_out, read_agent_path,
};
use acacia_navigation_ffi::status::{ERROR_INVALID_ARG, ERROR_NO_WORLD, TRUNCATED};
use acacia_navigation3d::NavMeshAgent3D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};
use glam::Vec3;

const MISSING_AGENT: &str = "entity has no NavMeshAgent3D";

pub(crate) fn vec3_from_ffi(v: FfiVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

pub(crate) fn vec3_to_ffi(v: Vec3) -> FfiVec3 {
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
        agent_mutate::<NavMeshAgent3D>(entity, "NavMeshAgent3D", MISSING_AGENT, NavMeshAgent3D::reset_path)
    })
}

/// Move the entity by a relative offset without touching its destination or cached path.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_move_by(entity: FfiEntity, offset: FfiVec3) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let off = vec3_from_ffi(offset);
        agent_move::<NavMeshAgent3D, Transform3D>(entity, MISSING_AGENT, "entity has no Transform3D", |local| {
            local.set_local_position((local.local_position().to_glam() + off).to_script());
        })
    })
}

/// Teleport the entity's NavMeshAgent3D and invalidate its cached path.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_warp(entity: FfiEntity, position: FfiVec3) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let position = vec3_from_ffi(position);
        agent_mutate::<NavMeshAgent3D>(entity, "NavMeshAgent3D", MISSING_AGENT, move |agent| {
            agent.warp(position)
        })
    })
}

/// Mark the active off-mesh link traversal complete on the entity's NavMeshAgent3D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent3d_complete_off_mesh_link(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        agent_mutate::<NavMeshAgent3D>(
            entity,
            "NavMeshAgent3D",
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
            agent.current_off_mesh_link().map(|link| FfiOffMeshLinkData {
                start: vec3_to_ffi(link.start()),
                end: vec3_to_ffi(link.end()),
                bidirectional: link.bidirectional() as u8,
                area: link.area().0,
                _pad0: 0,
                _pad1: 0,
                width: link.width(),
                tag_len: link.tag().len() as u32,
            })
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
        let tag = with_world(|world| {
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
