use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::StatusCode;
use acacia_storage::{decode_fields, encode_fields};

use super::{ensure_manager, map_error, read_data, write_output};

/// # Safety
///
/// `out_written` must point to a writable `u32`. When non-null, `out_buf` must
/// point to at least `buf_len` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_options_load(
    type_id: u32,
    out_buf: *mut u8,
    buf_len: u32,
    out_written: *mut u32,
) -> StatusCode {
    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        let fields = match manager.read_options(type_id) {
            Ok(Some(fields)) => fields,
            Ok(None) => {
                set_last_error("options type is not persisted");
                return StatusCode::ComponentNotFound;
            }
            Err(error) => return map_error(error),
        };
        let encoded = match encode_fields(&fields) {
            Ok(encoded) => encoded,
            Err(error) => return map_error(error),
        };
        unsafe { write_output(&encoded, out_buf, buf_len, out_written) }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// # Safety
///
/// `data` must point to `data_len` readable bytes, or be null when `data_len`
/// is zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_options_save(
    type_id: u32,
    data: *const u8,
    data_len: u32,
) -> StatusCode {
    let data = match unsafe { read_data(data, data_len) } {
        Ok(data) => data,
        Err(status) => return status,
    };
    let fields = match decode_fields(data) {
        Ok(fields) => fields,
        Err(error) => return map_error(error),
    };

    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        match manager.write_options(type_id, fields) {
            Ok(()) => StatusCode::Ok,
            Err(error) => map_error(error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// # Safety
///
/// The world pointer must be set before calling this function.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_options_reset(type_id: u32) -> StatusCode {
    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        match manager.reset_options(type_id) {
            Ok(()) => StatusCode::Ok,
            Err(error) => map_error(error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}
