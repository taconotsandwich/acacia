use acacia_scripting_core::abi::{query_out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::report;
use acacia_scripting_core::script_commands::{self, CommandStatusScope, CoreCommand};
use acacia_scripting_core::{FfiEntity, StatusCode};

fn validate_runtime_destroy_node(world: &acacia_ecs::World, entity: acacia_core::Entity) -> StatusCode {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return StatusCode::EntityDead;
    }

    // A root spawned earlier in this callback is only reserved. The destroy
    // queues behind the spawn and takes the whole spawned subtree at the flush.
    if script_commands::is_deferred() && script_commands::is_pending_node_root(world, entity) {
        return StatusCode::Ok;
    }

    if !acacia_node::is_node_entity(world, entity) {
        set_last_error("entity is not a node");
        return StatusCode::InvalidArgument;
    }

    if acacia_node::loaded_node_id_for_root(world, entity).is_some() {
        set_last_error("loaded root nodes must be unloaded with acacia_node_unload");
        return StatusCode::InvalidArgument;
    }

    StatusCode::Ok
}

fn destroy_runtime_node(world: &mut acacia_ecs::World, entity: acacia_core::Entity) {
    if crate::systems::is_entity_retiring(world, entity) {
        return;
    }
    if script_commands::is_deferred() {
        script_commands::push_command(CoreCommand::DespawnRecursive(entity));
    } else {
        world.despawn_recursive(entity);
    }
}

/// Destroy a runtime node and its descendants.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_destroy(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        CommandStatusScope::capture(|| {
            match with_world_mut(|world| {
                let entity = acacia_core::Entity::from(entity);
                if crate::systems::is_entity_retiring(world, entity) {
                    return StatusCode::Ok;
                }
                let status = validate_runtime_destroy_node(world, entity);
                if status != StatusCode::Ok {
                    return status;
                }

                destroy_runtime_node(world, entity);
                StatusCode::Ok
            }) {
                Some(status) => status,
                None => {
                    set_last_error("no world pointer set");
                    StatusCode::InternalError
                }
            }
        })
    })
}

/// Destroy runtime nodes and their descendants in a batch.
///
/// Each item follows scalar node-destroy validation. When `statuses` is
/// non-null, it receives one status per item. The return value is `Ok` only
/// when every item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// `entities` points to `count` readable [`FfiEntity`] values, or `count` is 0.
/// `statuses` is null or points to `count` writable [`StatusCode`] slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_destroy_batch(
    entities: *const FfiEntity,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if count == 0 {
            return StatusCode::Ok;
        }
        // SAFETY: C# passes `entities` as `count` readable entities.
        let entities = match unsafe { slice(entities, count) } {
            Ok(entities) => entities,
            Err(err) => return report("entities", err),
        };
        // SAFETY: C# passes `statuses` as `count` writable status slots, or null to skip them.
        let statuses = match unsafe { query_out_slice(statuses, count) } {
            Ok(statuses) => statuses,
            Err(err) => return report("statuses", err),
        };

        for slot in statuses.iter_mut() {
            slot.write(StatusCode::InvalidArgument);
        }

        let Some(status) = with_world_mut(|world| {
            let mut first_error = StatusCode::Ok;
            for (i, entity) in entities.iter().copied().enumerate() {
                let entity = acacia_core::Entity::from(entity);
                let status = CommandStatusScope::capture(|| {
                    let status = if crate::systems::is_entity_retiring(world, entity) {
                        StatusCode::Ok
                    } else {
                        validate_runtime_destroy_node(world, entity)
                    };
                    if status == StatusCode::Ok {
                        destroy_runtime_node(world, entity);
                    }
                    status
                });

                if let Some(slot) = statuses.get_mut(i) {
                    slot.write(status);
                }
                if first_error == StatusCode::Ok && status != StatusCode::Ok {
                    first_error = status;
                }
            }
            first_error
        }) else {
            set_last_error("no world pointer set");
            return StatusCode::InternalError;
        };

        status
    })
}

/// Destroy a runtime node and its descendants after a delay in seconds.
///
/// Inside a deferred scope the subtree is collected when the queued command
/// applies at the flush, not at this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_destroy_deferred(entity: FfiEntity, delay_seconds: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if !delay_seconds.is_finite() || delay_seconds < 0.0 {
            set_last_error("destroy delay must be finite and non-negative");
            return StatusCode::InvalidArgument;
        }

        CommandStatusScope::capture(|| {
            match with_world_mut(|world| {
                let entity = acacia_core::Entity::from(entity);
                if crate::systems::is_entity_retiring(world, entity) {
                    return StatusCode::Ok;
                }
                let status = validate_runtime_destroy_node(world, entity);
                if status != StatusCode::Ok {
                    return status;
                }

                if delay_seconds <= 0.0 {
                    destroy_runtime_node(world, entity);
                    return StatusCode::Ok;
                }

                // Inside a script callback the subtree is collected when the queued
                // command applies at the flush, so children spawned or reparented
                // under `entity` earlier in the same callback get timers too.
                if script_commands::is_deferred() {
                    script_commands::push_command(CoreCommand::DespawnRecursiveDelayed {
                        entity,
                        delay_secs: delay_seconds,
                    });
                } else {
                    world.push_delayed_destroy_recursive(entity, delay_seconds);
                }

                StatusCode::Ok
            }) {
                Some(status) => status,
                None => {
                    set_last_error("no world pointer set");
                    StatusCode::InternalError
                }
            }
        })
    })
}
