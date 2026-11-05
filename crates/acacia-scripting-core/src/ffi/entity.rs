use crate::error_buffer::set_last_error;
use crate::ffi::access;
use crate::script_commands::{is_deferred, CommandStatusScope, CoreCommand};
use crate::status::StatusCode;
use crate::types::{FfiBool, FfiEntity};

/// Spawn a new entity in the current World. Returns an FfiEntity with bits set
/// to zero if no World pointer is set (which also sets the last error).
///
/// Entity creation is always immediate (even in deferred mode) because the
/// caller needs a valid handle to use in subsequent commands.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_create() -> FfiEntity {
    tracing::trace!("acacia_entity_create called");
    match access::spawn_entity() {
        Ok(entity) => FfiEntity::from(entity),
        Err(_) => {
            set_last_error("no world pointer set");
            FfiEntity(0)
        }
    }
}

/// Spawn a batch of new entities in the current World.
///
/// Entity creation is always immediate, matching [`acacia_entity_create`].
///
/// # Safety
///
/// If `count` is non-zero, `out_entities` must point to `count` writable
/// [`FfiEntity`] values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_create_batch(
    out_entities: *mut FfiEntity,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if out_entities.is_null() {
        set_last_error("null entity create batch output pointer");
        return StatusCode::InvalidArgument;
    }

    let out_entities = unsafe { std::slice::from_raw_parts_mut(out_entities, count) };
    match access::write_world(|world| {
        for out_entity in out_entities {
            *out_entity = FfiEntity::from(world.spawn());
        }
    }) {
        Some(()) => StatusCode::Ok,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Despawn an entity. Returns `StatusCode::Ok` on success, `StatusCode::EntityDead`
/// if the entity is not alive, or `StatusCode::InternalError` if no World is set.
///
/// In deferred mode the despawn is buffered and applied during flush.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_destroy(entity: FfiEntity) -> StatusCode {
    CommandStatusScope::capture(|| {
        tracing::trace!("acacia_entity_destroy called entity={:?}", entity);
        let e = acacia_core::Entity::from(entity);
        match access::read_world(|world| {
            (
                world.is_alive(e),
                crate::script_teardown::is_entity_retiring(world, e),
            )
        }) {
            Some((false, _)) => {
                set_last_error("entity is not alive");
                StatusCode::EntityDead
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
            Some((true, true)) => StatusCode::Ok,
            Some((true, false)) if is_deferred() => {
                access::enqueue(CoreCommand::Despawn(e));
                StatusCode::Ok
            }
            // Immediate despawn. Managed script teardown fires via the World despawn
            // observer, inside `despawn`, before the entity's storage is removed.
            Some((true, false)) => match access::despawn_entity(e) {
                Ok(true) => StatusCode::Ok,
                _ => {
                    set_last_error("entity is not alive");
                    StatusCode::EntityDead
                }
            },
        }
    })
}

/// Despawn a batch of entities.
///
/// Each item follows scalar destroy semantics. In deferred mode, live entities
/// are enqueued for despawn during command flush.
///
/// # Safety
///
/// If `count` is non-zero, `entities` must point to `count` readable
/// [`FfiEntity`] values. `statuses`, when non-null, must point to `count`
/// writable [`StatusCode`] values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_destroy_batch(
    entities: *const FfiEntity,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entity destroy batch pointer");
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

    let Some(status) = access::write_world(|world| {
        let mut first_error = StatusCode::Ok;
        for (i, entity) in entities.iter().copied().enumerate() {
            let entity = acacia_core::Entity::from(entity);
            let status = CommandStatusScope::capture(|| {
                if !world.is_alive(entity) {
                    set_last_error("entity is not alive");
                    StatusCode::EntityDead
                } else if crate::script_teardown::is_entity_retiring(world, entity) {
                    StatusCode::Ok
                } else if is_deferred() {
                    access::enqueue(CoreCommand::Despawn(entity));
                    StatusCode::Ok
                } else if world.despawn(entity) {
                    // Managed script teardown fires via the World despawn observer.
                    StatusCode::Ok
                } else {
                    set_last_error("entity is not alive");
                    StatusCode::EntityDead
                }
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

/// Return whether the entity is currently alive.
/// Returns `FfiBool::FALSE` if the entity is dead or no World is set.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_is_alive(entity: FfiEntity) -> FfiBool {
    tracing::trace!("acacia_entity_is_alive called entity={:?}", entity);
    let e = acacia_core::Entity::from(entity);
    access::is_alive(e)
        .map(FfiBool::from)
        .unwrap_or(FfiBool::FALSE)
}

/// Return whether each entity in a batch is currently alive.
///
/// # Safety
///
/// If `count` is non-zero, `entities` must point to `count` readable
/// [`FfiEntity`] values and `out_values` must point to `count` writable
/// [`FfiBool`] values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_is_alive_batch(
    entities: *const FfiEntity,
    out_values: *mut FfiBool,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entity is-alive batch pointer");
        return StatusCode::InvalidArgument;
    }
    if out_values.is_null() {
        set_last_error("null entity is-alive batch output pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let out_values = unsafe { std::slice::from_raw_parts_mut(out_values, count) };

    let Some(()) = access::read_world(|world| {
        for (&entity, out_value) in entities.iter().zip(out_values.iter_mut()) {
            *out_value = FfiBool::from(world.is_alive(acacia_core::Entity::from(entity)));
        }
    }) else {
        set_last_error("no world pointer set");
        return StatusCode::InternalError;
    };

    StatusCode::Ok
}

#[cfg(test)]
#[path = "../tests/ffi/entity/mod.rs"]
mod tests;
