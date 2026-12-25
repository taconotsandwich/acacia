use acacia_animation3d::components::Animator3D;
use acacia_animation3d::engine;
use acacia_animation3d::graph::node::AnimationGraph3D;
use acacia_core::AssetId;
use acacia_ffi_abi::{ArgError, IdIn, IdOut, required};
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

pub(crate) fn write_graph(world: &mut acacia_ecs::World, entity: acacia_core::Entity, id: AssetId) {
    let handle = match world.get_resource::<AssetServer>() {
        Some(server) => server.load::<AnimationGraph3D>(id),
        None => acacia_loader::Handle::<AnimationGraph3D>::new(id),
    };
    if let Some(mut animator) = world.get_component_mut::<Animator3D>(entity) {
        engine::animator_set_graph_handle(&mut animator, handle);
        engine::animator_reset_graph_state(&mut animator);
    }
}

/// Bind an `AnimationGraph3D` to an entity's `Animator3D`, clearing runtime graph
/// state so the new graph starts from its defaults.
///
/// The graph id is resolved through the world's [`AssetServer`] so callers do
/// not need to pre-load the graph to keep it alive. When no `AssetServer`
/// resource is installed (e.g. unit-test contexts), it falls back to a bare
/// handle. `asset_id_ptr` holds the UUID bytes in RFC 4122 byte order.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_set_graph(entity: FfiEntity, asset_id_ptr: IdIn<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let id = match required(asset_id_ptr) {
            Ok(bytes) => AssetId::from_uuid(uuid::Uuid::from_bytes(*bytes)),
            Err(err) => return report("asset_id_ptr", err),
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
                acacia_scripting_ffi::domain_commands::push_domain_command(
                    crate::commands::AnimationCommand::SetAnimator3DGraph {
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
    })
}

/// Write the asset id of the `AnimationGraph3D` bound to an entity's `Animator3D`.
/// An animator with no graph bound writes the nil asset id.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_graph(entity: FfiEntity, out_asset_id_ptr: IdOut<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_asset_id_ptr.is_null() {
            return report("out_asset_id_ptr", ArgError::Null { len: None });
        }

        with_animator!(entity, |animator| {
            out_asset_id_ptr.write(*animator.graph_instance().id().value().as_bytes());
            StatusCode::Ok
        })
    })
}

#[cfg(test)]
#[path = "tests/graph/mod.rs"]
mod tests;
