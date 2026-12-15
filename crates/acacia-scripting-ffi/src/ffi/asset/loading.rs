use acacia_scripting_core::abi::{ArgError, IdIn, Out, slice, utf8};
use acacia_scripting_core::assets::{load_by_id, load_by_key, reload_from_bytes};
use acacia_scripting_core::{StatusCode, report};

use super::{asset_op, asset_status, non_blank, required_asset_id};

/// Load an asset by key string. Returns a handle via `out_handle`.
///
/// # Safety
///
/// `key_ptr` points to `key_len` readable UTF-8 bytes, or `key_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_load(key_ptr: *const u8, key_len: i32, out_handle: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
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
    acacia_scripting_core::abi::guard(|| {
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
    acacia_scripting_core::abi::guard(|| {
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
