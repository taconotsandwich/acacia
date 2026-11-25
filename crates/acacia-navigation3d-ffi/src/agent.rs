use acacia_core::Entity;
use acacia_ecs::LocalTransform3D;
use acacia_navigation_core::ffi::managed::{vec3_from_ffi, write_path_into_buffer};
use acacia_navigation_core::ffi::{
    ERROR_INVALID_ARG, ERROR_NO_WORLD, FFI_ERROR, FFI_FALSE, FFI_TRUE, TRUNCATED, ffi_bool,
};
use acacia_navigation3d::NavMeshAgent3D;
use acacia_scripting_core::abi::{ArgError, Out, copy_truncating, query_out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{
    read_world as with_world, write_component_or_report, write_world as with_world_mut,
};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};

/// FFI-safe view of an off-mesh link an agent is currently traversing.
/// Primitive-only so the C# side can `Marshal.PtrToStructure` it. The link's
/// tag (UTF-8 bytes, length given by `tag_len`) is fetched separately.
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

fn entity_or_default(ffi: FfiEntity) -> Entity {
    Entity::from(ffi)
}

/// Set the destination for an entity's NavMeshAgent3D. Returns true if the
/// destination changed.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent_set_destination(entity: FfiEntity, target: FfiVec3) -> u8 {
    let e = entity_or_default(entity);
    write_component_or_report::<NavMeshAgent3D, _>(e, "entity has no NavMeshAgent3D", |agent| {
        ffi_bool(agent.set_destination(vec3_from_ffi(target)))
    })
    .unwrap_or(FFI_ERROR)
}

/// Cancel the active path on the entity's NavMeshAgent3D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent_reset_path(entity: FfiEntity) -> StatusCode {
    let e = entity_or_default(entity);
    write_component_or_report::<NavMeshAgent3D, _>(e, "entity has no NavMeshAgent3D", |agent| {
        agent.reset_path();
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

/// Move the entity by a relative offset, without touching its
/// `NavMeshAgent3D` destination or cached path. Used by gameplay code that
/// wants to nudge the agent (e.g. knockback, dodge) while preserving the
/// pathfinding state. Updates `LocalTransform3D.position` in place.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent_move(entity: FfiEntity, offset: FfiVec3) -> StatusCode {
    let e = entity_or_default(entity);
    let off = vec3_from_ffi(offset);
    match with_world_mut(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if world.get_component::<NavMeshAgent3D>(e).is_none() {
            set_last_error("entity has no NavMeshAgent3D");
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

/// Teleport the entity's NavMeshAgent3D and invalidate its cached path.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent_warp(entity: FfiEntity, position: FfiVec3) -> StatusCode {
    let e = entity_or_default(entity);
    write_component_or_report::<NavMeshAgent3D, _>(e, "entity has no NavMeshAgent3D", |agent| {
        agent.warp(vec3_from_ffi(position));
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

/// Mark the active off-mesh link traversal complete on the entity's
/// NavMeshAgent3D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent_complete_off_mesh_link(entity: FfiEntity) -> StatusCode {
    let e = entity_or_default(entity);
    write_component_or_report::<NavMeshAgent3D, _>(e, "entity has no NavMeshAgent3D", |agent| {
        agent.complete_off_mesh_link();
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

/// Read the current velocity of the entity's NavMeshAgent3D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent_get_velocity(entity: FfiEntity, out: Out<'_, FfiVec3>) -> u8 {
    if out.is_null() {
        report("out", ArgError::Null { len: None });
        return FFI_ERROR;
    }
    let e = entity_or_default(entity);
    let velocity = with_world(|world| {
        world
            .get_component::<NavMeshAgent3D>(e)
            .map(|agent| agent.velocity())
    });
    match velocity {
        Some(Some(v)) => {
            out.write(FfiVec3::from(v));
            FFI_TRUE
        }
        Some(None) => {
            set_last_error("entity has no NavMeshAgent3D");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Read the pre-RVO preferred velocity of the entity's NavMeshAgent3D. Differs
/// from [`acacia_nav_agent_get_velocity`] only when RVO avoidance has
/// adjusted the velocity to avoid collisions.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent_get_desired_velocity(
    entity: FfiEntity,
    out: Out<'_, FfiVec3>,
) -> u8 {
    if out.is_null() {
        report("out", ArgError::Null { len: None });
        return FFI_ERROR;
    }
    let e = entity_or_default(entity);
    let velocity = with_world(|world| {
        world
            .get_component::<NavMeshAgent3D>(e)
            .map(|agent| agent.desired_velocity())
    });
    match velocity {
        Some(Some(v)) => {
            out.write(FfiVec3::from(v));
            FFI_TRUE
        }
        Some(None) => {
            set_last_error("entity has no NavMeshAgent3D");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Whether the entity's NavMeshAgent3D currently has a computed path.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent_has_path(entity: FfiEntity) -> u8 {
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent3D>(e)
            .map(|agent| !agent.path().is_empty())
    }) {
        Some(Some(has_path)) => ffi_bool(has_path),
        Some(None) => {
            set_last_error("entity has no NavMeshAgent3D");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Whether the entity's NavMeshAgent3D has an active destination but no path
/// computed yet.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent_path_pending(entity: FfiEntity) -> u8 {
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent3D>(e)
            .map(|agent| agent.destination().is_some() && agent.path().is_empty())
    }) {
        Some(Some(pending)) => ffi_bool(pending),
        Some(None) => {
            set_last_error("entity has no NavMeshAgent3D");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Whether the entity's NavMeshAgent3D is currently paused at an off-mesh link.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent_is_on_off_mesh_link(entity: FfiEntity) -> u8 {
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent3D>(e)
            .map(|agent| agent.is_on_off_mesh_link())
    }) {
        Some(Some(on_link)) => ffi_bool(on_link),
        Some(None) => {
            set_last_error("entity has no NavMeshAgent3D");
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent_get_current_off_mesh_link(
    entity: FfiEntity,
    out_data: Out<'_, FfiOffMeshLinkData>,
) -> u8 {
    if out_data.is_null() {
        report("out_data", ArgError::Null { len: None });
        return FFI_ERROR;
    }
    let e = entity_or_default(entity);
    let snapshot = with_world(|world| {
        world
            .get_component::<NavMeshAgent3D>(e)
            .and_then(|agent| agent.current_off_mesh_link().cloned())
    });
    match snapshot {
        Some(Some(link)) => {
            out_data.write(FfiOffMeshLinkData {
                start: FfiVec3::from(link.start),
                end: FfiVec3::from(link.end),
                bidirectional: link.bidirectional as u8,
                area: link.area,
                _pad0: 0,
                _pad1: 0,
                width: link.width,
                tag_len: link.tag.len() as u32,
            });
            FFI_TRUE
        }
        Some(None) => {
            if with_world(|world| world.get_component::<NavMeshAgent3D>(e).is_some())
                .unwrap_or(false)
            {
                FFI_FALSE
            } else {
                set_last_error("entity has no NavMeshAgent3D");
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
/// `out_tag` points to `out_capacity` writable bytes, or is null to ask only
/// for the tag length.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_agent_get_current_off_mesh_link_tag(
    entity: FfiEntity,
    out_tag: *mut u8,
    out_capacity: u32,
) -> i32 {
    // SAFETY: C# passes `out_tag` as `out_capacity` writable bytes, or null.
    let out_tag = match unsafe { query_out_slice(out_tag, out_capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out_tag", err);
            return ERROR_INVALID_ARG;
        }
    };
    let e = entity_or_default(entity);
    let tag = with_world(|world| {
        world
            .get_component::<NavMeshAgent3D>(e)
            .and_then(|agent| agent.current_off_mesh_link().map(|l| l.tag.clone()))
    });
    let tag = match tag {
        Some(Some(t)) => t,
        Some(None) => {
            if with_world(|world| world.get_component::<NavMeshAgent3D>(e).is_some())
                .unwrap_or(false)
            {
                return 0;
            }
            set_last_error("entity has no NavMeshAgent3D");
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
}

/// Whether the entity's NavMeshAgent3D has reached its destination.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent_has_reached(entity: FfiEntity) -> u8 {
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent3D>(e)
            .map(|agent| agent.has_reached_destination())
    }) {
        Some(Some(reached)) => ffi_bool(reached),
        Some(None) => {
            set_last_error("entity has no NavMeshAgent3D");
            FFI_ERROR
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR
        }
    }
}

/// Read the destination of the entity's NavMeshAgent3D. Returns true and fills
/// `out` if a destination is set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent_get_destination(entity: FfiEntity, out: Out<'_, FfiVec3>) -> u8 {
    if out.is_null() {
        report("out", ArgError::Null { len: None });
        return FFI_ERROR;
    }
    let e = entity_or_default(entity);
    let destination = with_world(|world| {
        world
            .get_component::<NavMeshAgent3D>(e)
            .and_then(|agent| agent.destination())
    });
    match destination {
        Some(Some(d)) => {
            out.write(FfiVec3::from(d));
            FFI_TRUE
        }
        Some(None) => {
            if with_world(|world| world.get_component::<NavMeshAgent3D>(e).is_some())
                .unwrap_or(false)
            {
                FFI_FALSE
            } else {
                set_last_error("entity has no NavMeshAgent3D");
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
/// NavMeshAgent3D. Returns 0.0 for an idle agent and NaN on invalid runtime state.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_agent_remaining_distance(entity: FfiEntity) -> f32 {
    let e = entity_or_default(entity);
    match with_world(|world| {
        world
            .get_component::<NavMeshAgent3D>(e)
            .map(|agent| agent.remaining_distance())
    }) {
        Some(Some(distance)) => distance,
        Some(None) => {
            set_last_error("entity has no NavMeshAgent3D");
            f32::NAN
        }
        None => {
            set_last_error("no world pointer set");
            f32::NAN
        }
    }
}

/// Copy the entity's NavMeshAgent3D path into the caller buffer. See
/// `acacia_nav_find_path` for the return-code contract.
///
/// # Safety
///
/// `out_waypoints` points to `out_capacity` writable `FfiVec3` slots, or is
/// null to ask only for the counts.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_agent_get_path(
    entity: FfiEntity,
    out_waypoints: *mut FfiVec3,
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
            .get_component::<NavMeshAgent3D>(e)
            .map(|agent| agent.path().clone())
    });
    match path_owned {
        Some(Some(path)) => write_path_into_buffer(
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
