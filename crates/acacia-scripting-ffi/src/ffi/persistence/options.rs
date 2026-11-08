use acacia_scripting_core::abi::{Out, query_out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};
use acacia_storage::{decode_fields, encode_fields};

use super::{ensure_manager, map_error, write_output};

/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_options_load(
    type_id: u32,
    out_buf: *mut u8,
    buf_len: u32,
    out_written: Out<'_, u32>,
) -> StatusCode {
    // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to
    // query the size.
    let out = match unsafe { query_out_slice(out_buf, buf_len) } {
        Ok(out) => out,
        Err(err) => return report("out_buf", err),
    };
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
        write_output(&encoded, out, out_written)
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// # Safety
///
/// `data` is null or points to `data_len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_options_save(
    type_id: u32,
    data: *const u8,
    data_len: u32,
) -> StatusCode {
    // SAFETY: C# passes `data` as `data_len` readable bytes.
    let data = match unsafe { slice(data, data_len) } {
        Ok(data) => data,
        Err(err) => return report("data", err),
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

#[unsafe(no_mangle)]
pub extern "C" fn acacia_options_reset(type_id: u32) -> StatusCode {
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
