use crate::error_buffer::{report, set_last_error};
use crate::ffi::{access, world_ptr::with_world};
use crate::status::StatusCode;
use crate::types::FfiEntity;
use acacia_ffi_abi::{ArgError, copy_exact, query_out_slice, utf8};

/// Read the entity's `Name` component into a caller-provided buffer.
///
/// Returns the number of UTF-8 bytes written on success. If `out_buf` is null
/// or `buf_len` is too small, returns the negated required size (e.g. -5 means
/// 5 bytes needed). Returns 0 if the entity has no `Name` component or is dead.
/// A negative `buf_len` sets the last error and is treated as no buffer.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes, or be null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_name(entity: FfiEntity, out_buf: *mut u8, buf_len: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                Default::default()
            }
        };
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
            let mut write_name = |name: &str| {
                let copied = copy_exact(out, name.as_bytes());
                if copied.is_complete() {
                    copied.written as i32
                } else {
                    -(copied.required as i32)
                }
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
    })
}

/// Set (or replace) the entity's `Name` component.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` bytes of valid UTF-8.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_set_name(entity: FfiEntity, name_ptr: *const u8, name_len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` bytes of UTF-8, unchanged for
        // the call.
        let name_str = match unsafe { utf8(name_ptr, name_len) } {
            // A null name is rejected, even when empty.
            Ok(_) if name_ptr.is_null() => return report("name", ArgError::Null { len: Some(0) }),
            Ok(name) => name.to_owned(),
            Err(err) => return report("name", err),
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
    })
}

#[cfg(test)]
#[path = "../tests/ffi/name/mod.rs"]
mod tests;
