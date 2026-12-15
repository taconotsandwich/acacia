use acacia_loader::catalog::GroupId;
use acacia_scripting_core::abi::{ArgError, IdOut, Out, copy_truncating, query_out_slice, utf8};
use acacia_scripting_core::assets::{
    AssetOpError, dispose_group, group_error_at, group_error_count, group_failed_count, group_has_failed,
    group_is_complete, group_loaded_count, group_total_count, load_group, load_label, preload_label,
};
use acacia_scripting_core::{StatusCode, report};

use super::{asset_op, asset_sentinel, asset_status, non_blank};

/// Answer a group question that reports its failure as -1.
fn group_count(count: Result<usize, AssetOpError>) -> i32 {
    match count {
        Ok(count) => count as i32,
        Err(error) => asset_sentinel(error.into(), -1),
    }
}

/// Read one group error, refusing a negative index the way an out-of-range one
/// is refused.
fn error_at(handle: u64, index: i32) -> Result<(acacia_core::AssetId, String), AssetOpError> {
    if index < 0 {
        return Err(AssetOpError::InvalidGroupErrorIndex);
    }
    group_error_at(handle, index as usize)
}

/// Load all assets with a label. Returns a group handle via `out_handle`.
///
/// # Safety
///
/// `label_ptr` points to `label_len` readable UTF-8 bytes, or `label_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_load_label(
    label_ptr: *const u8,
    label_len: i32,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `label_ptr` as `label_len` readable UTF-8 bytes.
        let label = match unsafe { utf8(label_ptr, label_len) } {
            Ok(label) => label,
            Err(err) => return report("label_ptr", err),
        };
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let Some(label) = non_blank(label, "label") else {
            return StatusCode::InvalidArgument;
        };

        match asset_op(|world| load_label(world, label)) {
            Ok(handle) => {
                out_handle.write(handle);
                StatusCode::Ok
            }
            Err(error) => asset_status(error),
        }
    })
}

/// Check if all assets in a group are loaded. Returns 1 if complete.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_group_is_complete(handle: u64) -> i32 {
    acacia_scripting_core::abi::guard(|| group_count(group_is_complete(handle).map(usize::from)))
}

/// Check if any asset in a group has failed. Returns 1 if failed.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_group_has_failed(handle: u64) -> i32 {
    acacia_scripting_core::abi::guard(|| group_count(group_has_failed(handle).map(usize::from)))
}

/// Number of assets in a group.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_group_total_count(handle: u64) -> i32 {
    acacia_scripting_core::abi::guard(|| group_count(group_total_count(handle)))
}

/// Number of successfully loaded assets in a group.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_group_loaded_count(handle: u64) -> i32 {
    acacia_scripting_core::abi::guard(|| group_count(group_loaded_count(handle)))
}

/// Number of failed assets in a group.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_group_failed_count(handle: u64) -> i32 {
    acacia_scripting_core::abi::guard(|| group_count(group_failed_count(handle)))
}

/// Number of detailed errors currently available for a group.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_group_error_count(handle: u64) -> i32 {
    acacia_scripting_core::abi::guard(|| group_count(group_error_count(handle)))
}

/// Copy the failed asset ID for a group error into a 16-byte UUID buffer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_group_error_id(handle: u64, index: i32, out_asset_id_ptr: IdOut<'_>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_asset_id_ptr.is_null() {
            return report("out_asset_id_ptr", ArgError::Null { len: None });
        }

        let (id, _) = match error_at(handle, index) {
            Ok(error) => error,
            Err(error) => return asset_status(error.into()),
        };

        out_asset_id_ptr.write(*id.uuid().as_bytes());
        StatusCode::Ok
    })
}

/// Get the loading error message for a failed asset in a group.
///
/// Returns the required UTF-8 byte length. If `out_ptr` is null or `out_len`
/// is zero, no bytes are written. Returns -1 when the handle or index is
/// invalid.
///
/// # Safety
///
/// `out_ptr` is null or points to `out_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_group_error_message(
    handle: u64,
    index: i32,
    out_ptr: *mut u8,
    out_len: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `out_len` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_ptr, out_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return -1;
            }
        };

        let (_, message) = match error_at(handle, index) {
            Ok(error) => error,
            Err(error) => return asset_sentinel(error.into(), -1),
        };

        copy_truncating(out, message.as_bytes()).required as i32
    })
}

/// Dispose a group handle, releasing all asset references.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_group_dispose(handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| match dispose_group(handle) {
        Ok(()) => StatusCode::Ok,
        Err(error) => asset_status(error.into()),
    })
}

/// Preload all assets matching a label at critical priority.
/// Returns a group handle via `out_handle`.
///
/// # Safety
///
/// `label_ptr` points to `label_len` readable UTF-8 bytes, or `label_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_preload(
    label_ptr: *const u8,
    label_len: i32,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `label_ptr` as `label_len` readable UTF-8 bytes.
        let label = match unsafe { utf8(label_ptr, label_len) } {
            Ok(label) => label,
            Err(err) => return report("label_ptr", err),
        };
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let Some(label) = non_blank(label, "label") else {
            return StatusCode::InvalidArgument;
        };

        match asset_op(|world| preload_label(world, label)) {
            Ok(handle) => {
                out_handle.write(handle);
                StatusCode::Ok
            }
            Err(error) => asset_status(error),
        }
    })
}

/// Load all assets in a content group by group ID.
/// Returns a group handle via `out_handle`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_load_group(group_id: u32, out_handle: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }

        match asset_op(|world| load_group(world, GroupId(group_id))) {
            Ok(handle) => {
                out_handle.write(handle);
                StatusCode::Ok
            }
            Err(error) => asset_status(error),
        }
    })
}
