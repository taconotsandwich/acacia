use crate::error_buffer::set_last_error;
use crate::ffi::access;
use crate::script_commands::{is_deferred, CoreCommand};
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

/// Despawn an entity. Returns `StatusCode::Ok` on success, `StatusCode::EntityDead`
/// if the entity is not alive, or `StatusCode::InternalError` if no World is set.
///
/// In deferred mode the despawn is buffered and applied during flush.
#[no_mangle]
pub extern "C" fn acacia_entity_destroy(entity: FfiEntity) -> StatusCode {
    tracing::trace!("acacia_entity_destroy called entity={:?}", entity);
    let e = acacia_core::Entity::from(entity);
    match access::is_alive(e) {
        Ok(false) => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        Err(_) => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        Ok(true) if is_deferred() => {
            access::enqueue(CoreCommand::Despawn(e));
            StatusCode::Ok
        }
        Ok(true) => match access::despawn_entity(e) {
            Ok(true) => StatusCode::Ok,
            _ => {
                set_last_error("entity is not alive");
                StatusCode::EntityDead
            }
        },
    }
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
}
