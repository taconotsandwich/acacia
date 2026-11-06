use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_storage::{decode_fields, encode_fields};

use super::{ensure_manager, map_error, read_data, read_metadata, write_output};

/// # Safety
///
/// `data` must point to `data_len` readable bytes, or be null when `data_len`
/// is zero. `metadata_keys` and `metadata_values` must each point to
/// `metadata_count` NUL-terminated UTF-8 string pointers, or be null when zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_write(
    slot_index: u32,
    data: *const u8,
    data_len: u32,
    metadata_keys: *const *const u8,
    metadata_values: *const *const u8,
    metadata_count: u32,
) -> StatusCode {
    let data = match unsafe { read_data(data, data_len) } {
        Ok(data) => data,
        Err(status) => return status,
    };
    let fields = match decode_fields(data) {
        Ok(fields) => fields,
        Err(error) => return map_error(error),
    };
    let metadata = match unsafe { read_metadata(metadata_keys, metadata_values, metadata_count) } {
        Ok(metadata) => metadata,
        Err(status) => return status,
    };

    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        match manager.write_save(slot_index, fields, metadata) {
            Ok(_) => StatusCode::Ok,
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
/// `out_written` and `out_schema_version` must each point to a writable `u32`.
/// When non-null, `out_buf` must point to at least `buf_len` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_read(
    slot_index: u32,
    out_buf: *mut u8,
    buf_len: u32,
    out_written: *mut u32,
    out_schema_version: *mut u32,
) -> StatusCode {
    if out_schema_version.is_null() {
        set_last_error("null out_schema_version pointer");
        return StatusCode::InvalidArgument;
    }

    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        let document = match manager.read_save(slot_index) {
            Ok(Some(document)) => document,
            Ok(None) => {
                set_last_error("save slot is empty");
                return StatusCode::ComponentNotFound;
            }
            Err(error) => return map_error(error),
        };

        let encoded = match encode_fields(&document.data) {
            Ok(encoded) => encoded,
            Err(error) => return map_error(error),
        };
        unsafe {
            *out_schema_version = document.schema_version;
            write_output(&encoded, out_buf, buf_len, out_written)
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// # Safety
///
/// `out_written` must point to a writable `u32`. When non-null, `out_buf` must
/// point to at least `buf_len` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_list_slots(
    out_buf: *mut u8,
    buf_len: u32,
    out_written: *mut u32,
) -> StatusCode {
    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        let slots = match manager.list_save_slots() {
            Ok(slots) => slots,
            Err(error) => return map_error(error),
        };
        let encoded = match serde_json::to_vec(&slots) {
            Ok(encoded) => encoded,
            Err(error) => {
                set_last_error(&format!("failed to serialize save slot list: {error}"));
                return StatusCode::InternalError;
            }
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
/// The world pointer must be set before calling this function.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_delete(slot_index: u32) -> StatusCode {
    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        match manager.delete_save(slot_index) {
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
/// `out_exists` must point to a writable `u8`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_exists(slot_index: u32, out_exists: *mut u8) -> StatusCode {
    if out_exists.is_null() {
        set_last_error("null out_exists pointer");
        return StatusCode::InvalidArgument;
    }

    with_world_mut(|world| {
        let manager = match ensure_manager(world) {
            Ok(manager) => manager,
            Err(status) => return status,
        };
        let exists = match manager.save_exists(slot_index) {
            Ok(exists) => exists,
            Err(error) => return map_error(error),
        };
        unsafe {
            *out_exists = u8::from(exists);
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}
