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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[path = "../tests/ffi/name/mod.rs"]
mod tests;
