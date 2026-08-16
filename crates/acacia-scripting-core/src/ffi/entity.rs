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
#[no_mangle]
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
#[no_mangle]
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
#[no_mangle]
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
#[no_mangle]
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
#[no_mangle]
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
#[no_mangle]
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
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup() -> World {
        clear_world_ptr();
        World::new()
    }

    #[test]
    fn create_entity_no_world_returns_zero() {
        clear_world_ptr();
        let e = acacia_entity_create();
        assert_eq!(e, FfiEntity(0));
    }

    #[test]
    fn create_entity_with_world() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let e = acacia_entity_create();
        assert_ne!(e, FfiEntity(0));
        assert_eq!(acacia_entity_is_alive(e), FfiBool::TRUE);

        clear_world_ptr();
    }

    #[test]
    fn create_entity_batch_with_world() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let mut entities = [FfiEntity(0); 3];
        let status = unsafe { acacia_entity_create_batch(entities.as_mut_ptr(), entities.len()) };
        assert_eq!(status, StatusCode::Ok);
        assert!(entities.iter().all(|&entity| entity != FfiEntity(0)));
        assert!(entities
            .iter()
            .all(|&entity| acacia_entity_is_alive(entity) == FfiBool::TRUE));

        clear_world_ptr();
    }

    #[test]
    fn create_entity_batch_validates_pointer_and_world() {
        clear_world_ptr();
        assert_eq!(
            unsafe { acacia_entity_create_batch(std::ptr::null_mut(), 0) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_entity_create_batch(std::ptr::null_mut(), 1) },
            StatusCode::InvalidArgument
        );

        let mut entities = [FfiEntity(0)];
        assert_eq!(
            unsafe { acacia_entity_create_batch(entities.as_mut_ptr(), 1) },
            StatusCode::InternalError
        );
    }

    #[test]
    fn destroy_entity_success() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let e = acacia_entity_create();
        let status = acacia_entity_destroy(e);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_entity_is_alive(e), FfiBool::FALSE);

        clear_world_ptr();
    }

    #[test]
    fn destroy_entity_batch_reports_partial_statuses() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let first = acacia_entity_create();
        let second = acacia_entity_create();
        let dead = acacia_entity_create();
        assert_eq!(acacia_entity_destroy(dead), StatusCode::Ok);
        let entities = [first, dead, second];
        let mut statuses = [StatusCode::Ok; 3];

        let status =
            unsafe { acacia_entity_destroy_batch(entities.as_ptr(), statuses.as_mut_ptr(), 3) };
        assert_eq!(status, StatusCode::EntityDead);
        assert_eq!(
            statuses,
            [StatusCode::Ok, StatusCode::EntityDead, StatusCode::Ok]
        );
        assert_eq!(acacia_entity_is_alive(first), FfiBool::FALSE);
        assert_eq!(acacia_entity_is_alive(second), FfiBool::FALSE);

        clear_world_ptr();
    }

    #[test]
    fn destroy_entity_batch_validates_pointer_and_world() {
        clear_world_ptr();
        assert_eq!(
            unsafe { acacia_entity_destroy_batch(std::ptr::null(), std::ptr::null_mut(), 0) },
            StatusCode::Ok
        );
        let mut statuses = [StatusCode::Ok];
        assert_eq!(
            unsafe { acacia_entity_destroy_batch(std::ptr::null(), statuses.as_mut_ptr(), 1) },
            StatusCode::InvalidArgument
        );
        let entities = [FfiEntity(1)];
        assert_eq!(
            unsafe { acacia_entity_destroy_batch(entities.as_ptr(), statuses.as_mut_ptr(), 1) },
            StatusCode::InternalError
        );
        assert_eq!(statuses[0], StatusCode::InvalidArgument);
    }

    #[test]
    fn destroy_dead_entity_returns_entity_dead() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let e = acacia_entity_create();
        acacia_entity_destroy(e);
        let status = acacia_entity_destroy(e);
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn destroy_no_world_returns_internal_error() {
        clear_world_ptr();
        let status = acacia_entity_destroy(FfiEntity(1));
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn is_alive_no_world_returns_false() {
        clear_world_ptr();
        assert_eq!(acacia_entity_is_alive(FfiEntity(1)), FfiBool::FALSE);
    }

    #[test]
    fn is_alive_batch_reads_mixed_entities() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let alive = acacia_entity_create();
        let dead = acacia_entity_create();
        assert_eq!(acacia_entity_destroy(dead), StatusCode::Ok);
        let entities = [alive, dead, FfiEntity(0)];
        let mut values = [FfiBool::TRUE; 3];

        let status = unsafe {
            acacia_entity_is_alive_batch(entities.as_ptr(), values.as_mut_ptr(), entities.len())
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(values, [FfiBool::TRUE, FfiBool::FALSE, FfiBool::FALSE]);

        clear_world_ptr();
    }

    #[test]
    fn is_alive_batch_validates_pointer_and_world() {
        clear_world_ptr();
        assert_eq!(
            unsafe { acacia_entity_is_alive_batch(std::ptr::null(), std::ptr::null_mut(), 0) },
            StatusCode::Ok
        );
        let entities = [FfiEntity(1)];
        let mut values = [FfiBool::TRUE];
        assert_eq!(
            unsafe { acacia_entity_is_alive_batch(std::ptr::null(), values.as_mut_ptr(), 1) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_entity_is_alive_batch(entities.as_ptr(), std::ptr::null_mut(), 1) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_entity_is_alive_batch(entities.as_ptr(), values.as_mut_ptr(), 1) },
            StatusCode::InternalError
        );
        assert_eq!(values[0], FfiBool::TRUE);
    }
}
