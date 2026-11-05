use acacia_loader::catalog::GroupId;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::{
    AssetOpError, dispose_group, group_error_at, group_error_count, group_failed_count,
    group_has_failed, group_is_complete, group_loaded_count, group_total_count, load_group,
    load_label, preload_label,
};
use acacia_scripting_core::error_buffer::set_last_error;

use super::{asset_op, asset_sentinel, asset_status, required_str};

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
/// `label_ptr` must point to valid UTF-8 bytes of length `label_len`.
/// `label_len` must be non-negative.
/// `out_handle` must point to a writable `u64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_load_label(
    label_ptr: *const u8,
    label_len: i32,
    out_handle: *mut u64,
) -> StatusCode {
    if label_ptr.is_null() || label_len < 0 || out_handle.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    let Some(label) = (unsafe { required_str(label_ptr, label_len, "label") }) else {
        return StatusCode::InvalidArgument;
    };

    match asset_op(|world| load_label(world, label)) {
        Ok(handle) => {
            unsafe { *out_handle = handle };
            StatusCode::Ok
        }
        Err(error) => asset_status(error),
    }
}

/// Check if all assets in a group are loaded. Returns 1 if complete.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_group_is_complete(handle: u64) -> i32 {
    group_count(group_is_complete(handle).map(usize::from))
}

/// Check if any asset in a group has failed. Returns 1 if failed.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_group_has_failed(handle: u64) -> i32 {
    group_count(group_has_failed(handle).map(usize::from))
}

/// Number of assets in a group.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_group_total_count(handle: u64) -> i32 {
    group_count(group_total_count(handle))
}

/// Number of successfully loaded assets in a group.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_group_loaded_count(handle: u64) -> i32 {
    group_count(group_loaded_count(handle))
}

/// Number of failed assets in a group.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_group_failed_count(handle: u64) -> i32 {
    group_count(group_failed_count(handle))
}

/// Number of detailed errors currently available for a group.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_group_error_count(handle: u64) -> i32 {
    group_count(group_error_count(handle))
}

/// Copy the failed asset ID for a group error into a 16-byte UUID buffer.
///
/// # Safety
///
/// `out_asset_id_ptr` must point to at least 16 writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_group_error_id(
    handle: u64,
    index: i32,
    out_asset_id_ptr: *mut u8,
) -> StatusCode {
    if out_asset_id_ptr.is_null() {
        set_last_error("null group error asset id output");
        return StatusCode::InvalidArgument;
    }

    let (id, _) = match error_at(handle, index) {
        Ok(error) => error,
        Err(error) => return asset_status(error.into()),
    };

    unsafe {
        std::ptr::copy_nonoverlapping(id.uuid().as_bytes().as_ptr(), out_asset_id_ptr, 16);
    }
    StatusCode::Ok
}

/// Get the loading error message for a failed asset in a group.
///
/// Returns the required UTF-8 byte length. If `out_ptr` is null or `out_len`
/// is zero, no bytes are written. Returns -1 when the handle or index is
/// invalid.
///
/// # Safety
///
/// When non-null, `out_ptr` must point to at least `out_len` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_group_error_message(
    handle: u64,
    index: i32,
    out_ptr: *mut u8,
    out_len: i32,
) -> i32 {
    if out_len < 0 {
        set_last_error("invalid output buffer length");
        return -1;
    }

    let (_, message) = match error_at(handle, index) {
        Ok(error) => error,
        Err(error) => return asset_sentinel(error.into(), -1),
    };

    let bytes = message.as_bytes();
    if out_ptr.is_null() || out_len == 0 {
        return bytes.len() as i32;
    }

    let copy_len = bytes.len().min(out_len as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, copy_len);
    }
    bytes.len() as i32
}

/// Dispose a group handle, releasing all asset references.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_group_dispose(handle: u64) -> StatusCode {
    match dispose_group(handle) {
        Ok(()) => StatusCode::Ok,
        Err(error) => asset_status(error.into()),
    }
}

/// Preload all assets matching a label at critical priority.
/// Returns a group handle via `out_handle`.
///
/// # Safety
///
/// `label_ptr` must point to valid UTF-8 bytes of length `label_len`.
/// `label_len` must be non-negative.
/// `out_handle` must point to a writable `u64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_preload(
    label_ptr: *const u8,
    label_len: i32,
    out_handle: *mut u64,
) -> StatusCode {
    if label_ptr.is_null() || label_len < 0 || out_handle.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    let Some(label) = (unsafe { required_str(label_ptr, label_len, "label") }) else {
        return StatusCode::InvalidArgument;
    };

    match asset_op(|world| preload_label(world, label)) {
        Ok(handle) => {
            unsafe { *out_handle = handle };
            StatusCode::Ok
        }
        Err(error) => asset_status(error),
    }
}

/// Load all assets in a content group by group ID.
/// Returns a group handle via `out_handle`.
///
/// # Safety
///
/// `out_handle` must point to a writable `u64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_load_group(
    group_id: u32,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    match asset_op(|world| load_group(world, GroupId(group_id))) {
        Ok(handle) => {
            unsafe { *out_handle = handle };
            StatusCode::Ok
        }
        Err(error) => asset_status(error),
    }
}
