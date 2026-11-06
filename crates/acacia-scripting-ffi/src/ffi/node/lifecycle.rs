use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_commands::{self, CommandStatusScope, CoreCommand};
use acacia_scripting_core::{FfiEntity, StatusCode};

fn validate_runtime_destroy_node(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
) -> StatusCode {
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
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_destroy(entity: FfiEntity) -> StatusCode {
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
}

/// Destroy runtime nodes and their descendants in a batch.
///
/// Each item follows scalar node-destroy validation. When `statuses` is
/// non-null, it receives one status per item. The return value is `Ok` only
/// when every item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is non-zero, `entities` must point to `count` readable
/// [`FfiEntity`] values. `statuses`, when non-null, must point to `count`
/// writable [`StatusCode`] values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_destroy_batch(
    entities: *const FfiEntity,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null node destroy batch pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let mut status_slice = if statuses.is_null() {
        None
    } else {
        Some(unsafe { std::slice::from_raw_parts_mut(statuses, count) })
    };

    for i in 0..count {
        if let Some(statuses) = status_slice.as_mut() {
            statuses[i] = StatusCode::InvalidArgument;
        }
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

            if let Some(statuses) = status_slice.as_mut() {
                statuses[i] = status;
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
}

/// Destroy a runtime node and its descendants after a delay in seconds.
///
/// Inside a deferred scope the subtree is collected when the queued command
/// applies at the flush, not at this call.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_destroy_deferred(
    entity: FfiEntity,
    delay_seconds: f32,
) -> StatusCode {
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
}
