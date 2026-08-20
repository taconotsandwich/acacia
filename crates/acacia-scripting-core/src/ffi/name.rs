use crate::error_buffer::set_last_error;
use crate::ffi::{access, world_ptr::with_world};
use crate::status::StatusCode;
use crate::types::FfiEntity;

/// Read the entity's `Name` component into a caller-provided buffer.
///
/// Returns the number of UTF-8 bytes written on success. If `out_buf` is null
/// or `buf_len` is too small, returns the negated required size (e.g. -5 means
/// 5 bytes needed). Returns 0 if the entity has no `Name` component or is dead.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_name(
    entity: FfiEntity,
    out_buf: *mut u8,
    buf_len: i32,
) -> i32 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return 0;
        }
        let pending = if crate::script_commands::is_deferred() {
            crate::script_commands::overlay_get_name(e)
        } else {
            None
        };
        let write_name = |name: &str| {
            let bytes = name.as_bytes();
            if out_buf.is_null() || (buf_len as usize) < bytes.len() {
                return -(bytes.len() as i32);
            }
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
            }
            bytes.len() as i32
        };
        match pending.as_deref() {
            Some(name) => write_name(name),
            None => match world.get_component::<acacia_ecs::tags::Name>(e) {
                Some(name) => write_name(&name.0),
                None => 0,
            },
        }
    })
    .unwrap_or(0)
}

/// Set (or replace) the entity's `Name` component.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_name(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    if name_ptr.is_null() || name_len < 0 {
        set_last_error("invalid name pointer or length");
        return StatusCode::InvalidArgument;
    }
    let name_str = match std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(name_ptr, name_len as usize)
    }) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            set_last_error("name is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    if crate::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        crate::script_commands::overlay_record_name(e, name_str.clone());
        access::enqueue(crate::script_commands::CoreCommand::SetName {
            entity: e,
            name: name_str,
        });
        return StatusCode::Ok;
    }

    let e = acacia_core::Entity::from(entity);
    match access::insert_component(e, acacia_ecs::tags::Name(name_str)) {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::EntityDead => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        StatusCode::InternalError => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        status => status,
    }
}

#[cfg(test)]
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use crate::ffi::entity::acacia_entity_create;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup() -> World {
        clear_world_ptr();
        let mut world = World::new();
        world.register_component::<acacia_ecs::tags::Name>("Name");
        world
    }

    #[test]
    fn set_and_get_name_round_trip() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let name = b"TestEntity";
        let status = unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        let mut buf = [0u8; 64];
        let len = unsafe { acacia_entity_get_name(entity, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 10);
        assert_eq!(&buf[..len as usize], b"TestEntity");

        clear_world_ptr();
    }

    #[test]
    fn get_name_null_buffer_returns_negative_required_size() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let name = b"Hello";
        unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };

        let len = unsafe { acacia_entity_get_name(entity, std::ptr::null_mut(), 0) };
        assert_eq!(len, -5);

        clear_world_ptr();
    }

    #[test]
    fn get_name_buffer_too_small_returns_negative_required_size() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let name = b"Hello";
        unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };

        let mut buf = [0u8; 2];
        let len = unsafe { acacia_entity_get_name(entity, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, -5);

        clear_world_ptr();
    }

    #[test]
    fn get_name_no_name_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut buf = [0u8; 64];
        let len = unsafe { acacia_entity_get_name(entity, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 0);

        clear_world_ptr();
    }

    #[test]
    fn get_name_dead_entity_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let name = b"Alive";
        unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };
        crate::ffi::entity::acacia_entity_destroy(entity);

        let mut buf = [0u8; 64];
        let len = unsafe { acacia_entity_get_name(entity, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 0);

        clear_world_ptr();
    }

    #[test]
    fn set_name_dead_entity_returns_entity_dead() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);

        let name = b"Nope";
        let status = unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn set_name_null_ptr_returns_invalid_argument() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_entity_set_name(entity, std::ptr::null(), 5) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn set_name_negative_len_returns_invalid_argument() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let name = b"x";
        let status = unsafe { acacia_entity_set_name(entity, name.as_ptr(), -1) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn set_name_no_world_returns_internal_error() {
        clear_world_ptr();
        let name = b"test";
        let status =
            unsafe { acacia_entity_set_name(FfiEntity(1), name.as_ptr(), name.len() as i32) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn get_name_no_world_returns_zero() {
        clear_world_ptr();
        let mut buf = [0u8; 64];
        let len =
            unsafe { acacia_entity_get_name(FfiEntity(1), buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 0);
    }

    #[test]
    fn deferred_name_reads_pending_write() {
        use crate::script_commands::{
            begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
        };

        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let original = b"Original";
        let status =
            unsafe { acacia_entity_set_name(entity, original.as_ptr(), original.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        enter_deferred();
        begin_script_overlay();

        let renamed = b"Renamed";
        let status =
            unsafe { acacia_entity_set_name(entity, renamed.as_ptr(), renamed.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        let mut buf = [0u8; 32];
        let len = unsafe { acacia_entity_get_name(entity, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(&buf[..len as usize], b"Renamed");

        let live = world
            .get_component::<acacia_ecs::tags::Name>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(live.0, "Original");

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }
}
