use acacia_ffi_abi::{ArgError, IdIn, Out, slice, utf8};
use acacia_scripting_core::assets::{get_loaded_by_id, load_by_id, load_by_key, reload_from_bytes};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};

use super::catalog::{catalog_type_matches_request, is_known_requested_type};
use super::{asset_op, asset_status, non_blank, required_asset_id};

/// Load an asset by key string. Returns a handle via `out_handle`.
///
/// # Safety
///
/// `key_ptr` points to `key_len` readable UTF-8 bytes, or `key_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_load(key_ptr: *const u8, key_len: i32, out_handle: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `key_ptr` as `key_len` readable UTF-8 bytes.
        let key = match unsafe { utf8(key_ptr, key_len) } {
            Ok(key) => key,
            Err(err) => return report("key_ptr", err),
        };
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let Some(key) = non_blank(key, "key") else {
            return StatusCode::InvalidArgument;
        };

        match asset_op(|world| load_by_key(world, key)) {
            Ok(handle) => {
                out_handle.write(handle);
                StatusCode::Ok
            }
            Err(error) => asset_status(error),
        }
    })
}

/// Load an asset by stable asset ID. Returns a handle via `out_handle`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_load_ref(asset_id_ptr: IdIn<'_>, out_handle: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }

        let Some(id) = required_asset_id(asset_id_ptr, "asset_id_ptr") else {
            return StatusCode::InvalidArgument;
        };

        match asset_op(|world| load_by_id(world, id)) {
            Ok(handle) => {
                out_handle.write(handle);
                StatusCode::Ok
            }
            Err(error) => asset_status(error),
        }
    })
}

/// Return a script handle for an already loaded asset whose type matches
/// `type_name_ptr` without starting a load, or write 0 to `out_handle` when
/// the asset is not loaded or does not match.
///
/// # Safety
///
/// `type_name_ptr` points to `type_name_len` readable UTF-8 bytes, or
/// `type_name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_get_loaded_ref(
    asset_id_ptr: IdIn<'_>,
    type_name_ptr: *const u8,
    type_name_len: i32,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `type_name_ptr` as `type_name_len` readable UTF-8 bytes.
        let requested_type = match unsafe { utf8(type_name_ptr, type_name_len) } {
            Ok(text) => text,
            Err(err) => return report("type_name_ptr", err),
        };
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let Some(requested_type) = non_blank(requested_type, "requested asset type") else {
            return StatusCode::InvalidArgument;
        };
        if !is_known_requested_type(requested_type) {
            set_last_error(&format!("unknown requested asset type: {requested_type}"));
            return StatusCode::InvalidArgument;
        }
        let Some(id) = required_asset_id(asset_id_ptr, "asset_id_ptr") else {
            return StatusCode::InvalidArgument;
        };

        match asset_op(|world| {
            get_loaded_by_id(world, id, |actual| catalog_type_matches_request(actual, requested_type))
        }) {
            Ok(handle) => {
                out_handle.write(handle.unwrap_or(0));
                StatusCode::Ok
            }
            Err(error) => asset_status(error),
        }
    })
}

/// Reload an already tracked asset from raw bytes using its registered loader.
///
/// # Safety
///
/// `data_ptr` points to `data_len` readable bytes, or `data_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_reload_ref(
    asset_id_ptr: IdIn<'_>,
    data_ptr: *const u8,
    data_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `data_ptr` as `data_len` readable asset bytes.
        let data = match unsafe { slice(data_ptr, data_len) } {
            Ok(data) => data,
            Err(err) => return report("data_ptr", err),
        };
        let Some(id) = required_asset_id(asset_id_ptr, "asset_id_ptr") else {
            return StatusCode::InvalidArgument;
        };

        match asset_op(|world| reload_from_bytes(world, id, data)) {
            Ok(()) => StatusCode::Ok,
            Err(error) => asset_status(error),
        }
    })
}
