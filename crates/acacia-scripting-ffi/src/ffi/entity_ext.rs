use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_component, read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;

const RENDER_LAYERS_KEY: &str = "acacia.entity.render_layers";

/// Read every render membership bit; absent membership uses the default layer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_render_layers(entity: FfiEntity) -> u32 {
    acacia_scripting_core::abi::guard(|| {
        let entity = entity.into();
        script_commands::overlay_get_value::<u32>(entity, RENDER_LAYERS_KEY)
            .unwrap_or_else(|| read_component::<acacia_ecs::RenderLayers, _>(entity, |layers| layers.0).unwrap_or(1))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_set_render_layers(entity: FfiEntity, mask: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_world_mut(|world| {
            let entity = entity.into();
            if !world.is_alive(entity) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if script_commands::is_deferred() && script_commands::is_pending_node_root(world, entity) {
                script_commands::overlay_record_value(entity, RENDER_LAYERS_KEY, mask);
                script_commands::push_world_command(move |world| {
                    if acacia_node::is_node_entity(world, entity) {
                        world.add_component(entity, acacia_ecs::RenderLayers(mask));
                    }
                });
            } else {
                world.add_component(entity, acacia_ecs::RenderLayers(mask));
            }
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Destroy the entity after a delay in seconds.
///
/// When `delay_seconds` is greater than zero the entity is registered for
/// delayed destruction and will be despawned after the timer expires (using
/// real/unscaled time).  A delay of zero or less falls back to an immediate
/// deferred despawn via the command buffer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_destroy_deferred(entity: FfiEntity, delay_seconds: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if delay_seconds > 0.0 {
            match with_world_mut(|world| {
                let e = acacia_core::Entity::from(entity);
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                if crate::systems::is_entity_retiring(world, e) {
                    return StatusCode::Ok;
                }
                world.push_delayed_destroy(e, delay_seconds);
                StatusCode::Ok
            }) {
                Some(s) => s,
                None => {
                    set_last_error("no world pointer set");
                    StatusCode::InternalError
                }
            }
        } else {
            match with_world(|world| {
                let e = acacia_core::Entity::from(entity);
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                if crate::systems::is_entity_retiring(world, e) {
                    return StatusCode::Ok;
                }
                acacia_scripting_core::script_commands::push_command(
                    acacia_scripting_core::script_commands::CoreCommand::Despawn(e),
                );
                StatusCode::Ok
            }) {
                Some(s) => s,
                None => {
                    set_last_error("no world pointer set");
                    StatusCode::InternalError
                }
            }
        }
    })
}
