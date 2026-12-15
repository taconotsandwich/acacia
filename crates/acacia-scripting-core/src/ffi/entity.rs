use crate::error_buffer::{report, set_last_error};
use crate::ffi::access;
use crate::ffi::batch::{each_status, fill_in_world};
use crate::script_commands::{CommandStatusScope, CoreCommand, is_deferred};
use crate::status::StatusCode;
use crate::types::{FfiBool, FfiEntity};
use acacia_ffi_abi::{out_slice, query_out_slice, slice};

/// Spawn a new entity in the current World. Returns an FfiEntity with bits set
/// to zero if no World pointer is set (which also sets the last error).
///
/// Entity creation is always immediate (even in deferred mode) because the
/// caller needs a valid handle to use in subsequent commands.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_create() -> FfiEntity {
    acacia_ffi_abi::guard(|| {
        tracing::trace!("acacia_entity_create called");
        match access::spawn_entity() {
            Ok(entity) => FfiEntity::from(entity),
            Err(_) => {
                set_last_error("no world pointer set");
                FfiEntity(0)
            }
        }
    })
}

/// Spawn a batch of new entities in the current World.
///
/// Entity creation is always immediate, matching [`acacia_entity_create`].
///
/// # Safety
///
/// If `count` is non-zero, `out_entities` must point to `count` writable
/// [`FfiEntity`] values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_create_batch(out_entities: *mut FfiEntity, count: usize) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_entities` as `count` writable entities.
        let out_entities = match unsafe { out_slice(out_entities, count) } {
            Ok(out) => out,
            Err(err) => return report("out_entities", err),
        };
        if out_entities.is_empty() {
            return StatusCode::Ok;
        }
        match access::write_world(|world| {
            for out_entity in out_entities {
                out_entity.write(FfiEntity::from(world.spawn()));
            }
        }) {
            Some(()) => StatusCode::Ok,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Despawn an entity. Returns `StatusCode::Ok` on success, `StatusCode::EntityDead`
/// if the entity is not alive, or `StatusCode::InternalError` if no World is set.
///
/// In deferred mode the despawn is buffered and applied during flush.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_destroy(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        CommandStatusScope::capture(|| {
            tracing::trace!("acacia_entity_destroy called entity={:?}", entity);
            let e = acacia_core::Entity::from(entity);
            match access::read_world(|world| (world.is_alive(e), crate::script_teardown::is_entity_retiring(world, e)))
            {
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_destroy_batch(
    entities: *const FfiEntity,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `entities` as `count` readable entities.
        let entities = match unsafe { slice(entities, count) } {
            Ok(entities) => entities,
            Err(err) => return report("entities", err),
        };
        // SAFETY: C# passes `statuses` as `count` writable statuses, or null for none.
        let statuses = match unsafe { query_out_slice(statuses, count) } {
            Ok(statuses) => statuses,
            Err(err) => return report("statuses", err),
        };
        if entities.is_empty() {
            return StatusCode::Ok;
        }
        for slot in statuses.iter_mut() {
            slot.write(StatusCode::InvalidArgument);
        }

        let Some(status) = access::write_world(|world| {
            each_status(entities.iter().copied(), statuses, |entity| {
                let entity = acacia_core::Entity::from(entity);
                CommandStatusScope::capture(|| {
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
                })
            })
        }) else {
            set_last_error("no world pointer set");
            return StatusCode::InternalError;
        };

        status
    })
}

/// Return whether the entity is currently alive.
/// Returns `FfiBool::FALSE` if the entity is dead or no World is set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_is_alive(entity: FfiEntity) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        tracing::trace!("acacia_entity_is_alive called entity={:?}", entity);
        let e = acacia_core::Entity::from(entity);
        access::is_alive(e).map(FfiBool::from).unwrap_or(FfiBool::FALSE)
    })
}

/// Return whether each entity in a batch is currently alive.
///
/// # Safety
///
/// If `count` is non-zero, `entities` must point to `count` readable
/// [`FfiEntity`] values and `out_values` must point to `count` writable
/// [`FfiBool`] values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_is_alive_batch(
    entities: *const FfiEntity,
    out_values: *mut FfiBool,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `entities` as `count` readable entities.
        let entities = match unsafe { slice(entities, count) } {
            Ok(entities) => entities,
            Err(err) => return report("entities", err),
        };
        // SAFETY: C# passes `out_values` as `count` writable bools.
        let out_values = match unsafe { out_slice(out_values, count) } {
            Ok(out) => out,
            Err(err) => return report("out_values", err),
        };
        fill_in_world(entities.iter().copied(), out_values, |world, entity| {
            FfiBool::from(world.is_alive(acacia_core::Entity::from(entity)))
        })
    })
}

#[cfg(test)]
#[path = "../tests/ffi/entity/mod.rs"]
mod tests;
