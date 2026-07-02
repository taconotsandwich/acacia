use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::StatusCode;

use super::{alloc_asset_handle, asset_id_from_ptr};

/// Load an asset by key string. Returns a handle via `out_handle`.
///
/// # Safety
///
/// `key_ptr` must point to valid UTF-8 bytes of length `key_len`.
/// `key_len` must be non-negative.
/// `out_handle` must point to a writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_load(
    key_ptr: *const u8,
    key_len: i32,
    out_handle: *mut u64,
) -> StatusCode {
    if key_ptr.is_null() || key_len < 0 || out_handle.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    let key_slice = unsafe { std::slice::from_raw_parts(key_ptr, key_len as usize) };
    let key_str = match std::str::from_utf8(key_slice) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("key is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };
    if key_str.trim().is_empty() {
        set_last_error("key cannot be empty");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return StatusCode::InternalError;
            }
        };

        match server.load_by_key_untyped(key_str) {
            Ok(handle) => {
                let ffi_handle = alloc_asset_handle(handle);
                unsafe { *out_handle = ffi_handle };
                StatusCode::Ok
            }
            Err(e) => {
                set_last_error(&format!("{e}"));
                StatusCode::InternalError
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Load an asset by stable asset ID. Returns a handle via `out_handle`.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
/// `out_handle` must point to a writable `u64`.
#[no_mangle]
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

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return StatusCode::InternalError;
            }
        };

        match server.load_by_id_untyped(id) {
            Ok(handle) => {
                let ffi_handle = alloc_asset_handle(handle);
                unsafe { *out_handle = ffi_handle };
                StatusCode::Ok
            }
            Err(e) => {
                set_last_error(&format!("{e}"));
                StatusCode::InternalError
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Reload an already tracked asset from raw bytes using its registered loader.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
/// `data_ptr` must point to `data_len` readable bytes when `data_len` is positive.
#[no_mangle]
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

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return StatusCode::InternalError;
            }
        };

        match server.perform_reload(id, data) {
            Ok(()) => StatusCode::Ok,
            Err(err) => {
                set_last_error(&format!("{err}"));
                StatusCode::InternalError
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
