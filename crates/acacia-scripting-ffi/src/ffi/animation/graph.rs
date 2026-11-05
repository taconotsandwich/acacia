use acacia_animation3d::components::Animator3D;
use acacia_animation3d::graph::node::AnimationGraph;
use acacia_core::AssetId;
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode};

unsafe fn asset_id_from_ptr(asset_id_ptr: *const u8) -> Option<AssetId> {
    if asset_id_ptr.is_null() {
        set_last_error("null AnimationGraph id pointer");
        return None;
    }

    let bytes = unsafe { std::slice::from_raw_parts(asset_id_ptr, 16) };
    match uuid::Uuid::from_slice(bytes) {
        Ok(uuid) => Some(AssetId::from_uuid(uuid)),
        Err(_) => {
            set_last_error("invalid AnimationGraph id");
            None
        }
    }
}

pub(crate) fn write_graph(world: &mut acacia_ecs::World, entity: acacia_core::Entity, id: AssetId) {
    let handle = match world.get_resource::<AssetServer>() {
        Some(server) => server.load::<AnimationGraph>(id),
        None => acacia_loader::Handle::<AnimationGraph>::new(id),
    };
    if let Some(animator) = world.get_component_mut::<Animator3D>(entity) {
        animator.set_graph_handle(handle);
        animator.reset_graph_state();
    }
}

/// Bind an `AnimationGraph` to an entity's `Animator3D`, clearing runtime graph
/// state so the new graph starts from its defaults.
///
/// The graph id is resolved through the world's [`AssetServer`] so callers do
/// not need to pre-load the graph to keep it alive. When no `AssetServer`
/// resource is installed (e.g. unit-test contexts), it falls back to a bare
/// handle.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_graph(
    entity: FfiEntity,
    asset_id_ptr: *const u8,
) -> StatusCode {
    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return StatusCode::InvalidArgument;
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<Animator3D>(e).is_none() {
                set_last_error("entity has no Animator3D");
                return StatusCode::ComponentNotFound;
            }
            crate::domain_commands::push_domain_command(
                crate::domain_commands::AnimationCommand::SetAnimator3DGraph {
                    entity: e,
                    graph_id: id,
                },
            );
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if world.get_component::<Animator3D>(e).is_none() {
            set_last_error("entity has no Animator3D");
            return StatusCode::ComponentNotFound;
        }
        write_graph(world, e, id);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Write the asset id of the `AnimationGraph` bound to an entity's `Animator3D`.
/// An animator with no graph bound writes the nil asset id.
///
/// # Safety
///
/// `out_asset_id_ptr` must point to at least 16 writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_graph(
    entity: FfiEntity,
    out_asset_id_ptr: *mut u8,
) -> StatusCode {
    if out_asset_id_ptr.is_null() {
        set_last_error("null output asset id pointer");
        return StatusCode::InvalidArgument;
    }

    with_animator!(entity, |animator| {
        let graph_id = animator.graph_instance.graph_id();
        unsafe {
            std::ptr::copy_nonoverlapping(
                graph_id.uuid().as_bytes().as_ptr(),
                out_asset_id_ptr,
                16,
            );
        }
        StatusCode::Ok
    })
}

#[cfg(test)]
#[path = "../../tests/ffi/animation/graph/mod.rs"]
mod tests;
