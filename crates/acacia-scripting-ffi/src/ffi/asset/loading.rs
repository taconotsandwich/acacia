use acacia_scripting_core::assets::{load_by_id, load_by_key, reload_from_bytes};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::StatusCode;

use super::{asset_id_from_ptr, asset_op, asset_status, required_str};

/// Load an asset by key string. Returns a handle via `out_handle`.
///
/// # Safety
///
/// `key_ptr` must point to valid UTF-8 bytes of length `key_len`.
/// `key_len` must be non-negative.
/// `out_handle` must point to a writable `u64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_load(
    key_ptr: *const u8,
    key_len: i32,
    out_handle: *mut u64,
) -> StatusCode {
    if key_ptr.is_null() || key_len < 0 || out_handle.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    let Some(key) = (unsafe { required_str(key_ptr, key_len, "key") }) else {
        return StatusCode::InvalidArgument;
    };

    match asset_op(|world| load_by_key(world, key)) {
        Ok(handle) => {
            unsafe { *out_handle = handle };
            StatusCode::Ok
        }
        Err(error) => asset_status(error),
    }
}

/// Load an asset by stable asset ID. Returns a handle via `out_handle`.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
/// `out_handle` must point to a writable `u64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_load_ref(
    asset_id_ptr: *const u8,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return StatusCode::InvalidArgument;
    };

    match asset_op(|world| load_by_id(world, id)) {
        Ok(handle) => {
            unsafe { *out_handle = handle };
            StatusCode::Ok
        }
        Err(error) => asset_status(error),
    }
}

/// Reload an already tracked asset from raw bytes using its registered loader.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
/// `data_ptr` must point to `data_len` readable bytes when `data_len` is positive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_reload_ref(
    asset_id_ptr: *const u8,
    data_ptr: *const u8,
    data_len: i32,
) -> StatusCode {
    if data_len < 0 || (data_ptr.is_null() && data_len > 0) {
        set_last_error("invalid reload data");
        return StatusCode::InvalidArgument;
    }
    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return StatusCode::InvalidArgument;
    };
    let data = if data_len == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(data_ptr, data_len as usize) }
    };

    match asset_op(|world| reload_from_bytes(world, id, data)) {
        Ok(()) => StatusCode::Ok,
        Err(error) => asset_status(error),
    }
}
