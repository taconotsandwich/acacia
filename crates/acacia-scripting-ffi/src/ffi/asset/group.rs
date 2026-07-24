use std::sync::OnceLock;

use dashmap::DashMap;

use acacia_core::AssetId;
use acacia_loader::catalog::GroupId;
use acacia_loader::group_handle::GroupHandle;
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::StatusCode;

static GROUP_HANDLES: OnceLock<DashMap<u64, GroupHandle>> = OnceLock::new();

pub(super) fn group_handles() -> &'static DashMap<u64, GroupHandle> {
    GROUP_HANDLES.get_or_init(DashMap::new)
}

fn group_error_at(handle: u64, index: i32) -> Option<(AssetId, String)> {
    if index < 0 {
        return None;
    }

    let group = group_handles().get(&handle)?;
    group.errors().into_iter().nth(index as usize)
}

/// Load all assets with a label. Returns a group handle via `out_handle`.
///
/// # Safety
///
/// `label_ptr` must point to valid UTF-8 bytes of length `label_len`.
/// `label_len` must be non-negative.
/// `out_handle` must point to a writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_load_label(
    label_ptr: *const u8,
    label_len: i32,
    out_handle: *mut u64,
) -> StatusCode {
    if label_ptr.is_null() || label_len < 0 || out_handle.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    let label_slice = unsafe { std::slice::from_raw_parts(label_ptr, label_len as usize) };
    let label_str = match std::str::from_utf8(label_slice) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("label is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };
    if label_str.trim().is_empty() {
        set_last_error("label cannot be empty");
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

        let group = server.load_label(label_str);
        let ffi_handle = acacia_scripting_core::ffi::async_ops::alloc_handle();
        group_handles().insert(ffi_handle, group);
        unsafe { *out_handle = ffi_handle };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Check if all assets in a group are loaded. Returns 1 if complete.
#[no_mangle]
pub extern "C" fn acacia_group_is_complete(handle: u64) -> i32 {
    group_handles()
        .get(&handle)
        .map(|g| if g.is_complete() { 1 } else { 0 })
        .unwrap_or_else(|| {
            set_last_error("invalid asset group handle");
            -1
        })
}

/// Check if any asset in a group has failed. Returns 1 if failed.
#[no_mangle]
pub extern "C" fn acacia_group_has_failed(handle: u64) -> i32 {
    group_handles()
        .get(&handle)
        .map(|g| if g.has_failed() { 1 } else { 0 })
        .unwrap_or_else(|| {
            set_last_error("invalid asset group handle");
            -1
        })
}

/// Number of assets in a group.
#[no_mangle]
pub extern "C" fn acacia_group_total_count(handle: u64) -> i32 {
    group_handles()
        .get(&handle)
        .map(|g| g.total_count() as i32)
        .unwrap_or_else(|| {
            set_last_error("invalid asset group handle");
            -1
        })
}

/// Number of successfully loaded assets in a group.
#[no_mangle]
pub extern "C" fn acacia_group_loaded_count(handle: u64) -> i32 {
    group_handles()
        .get(&handle)
        .map(|g| g.loaded_count() as i32)
        .unwrap_or_else(|| {
            set_last_error("invalid asset group handle");
            -1
        })
}

/// Number of failed assets in a group.
#[no_mangle]
pub extern "C" fn acacia_group_failed_count(handle: u64) -> i32 {
    group_handles()
        .get(&handle)
        .map(|g| g.failed_count() as i32)
        .unwrap_or_else(|| {
            set_last_error("invalid asset group handle");
            -1
        })
}

/// Number of detailed errors currently available for a group.
#[no_mangle]
pub extern "C" fn acacia_group_error_count(handle: u64) -> i32 {
    group_handles()
        .get(&handle)
        .map(|g| g.errors().len() as i32)
        .unwrap_or_else(|| {
            set_last_error("invalid asset group handle");
            -1
        })
}

/// Copy the failed asset ID for a group error into a 16-byte UUID buffer.
///
/// # Safety
///
/// `out_asset_id_ptr` must point to at least 16 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_group_error_id(
    handle: u64,
    index: i32,
    out_asset_id_ptr: *mut u8,
) -> StatusCode {
    if out_asset_id_ptr.is_null() {
        set_last_error("null group error asset id output");
        return StatusCode::InvalidArgument;
    }

    let Some((id, _)) = group_error_at(handle, index) else {
        set_last_error("invalid group error index");
        return StatusCode::InvalidArgument;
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
#[no_mangle]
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

    let Some((_, message)) = group_error_at(handle, index) else {
        set_last_error("invalid group error index");
        return -1;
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
#[no_mangle]
pub extern "C" fn acacia_group_dispose(handle: u64) -> StatusCode {
    match group_handles().remove(&handle) {
        Some(_) => StatusCode::Ok,
        None => {
            set_last_error("invalid asset group handle");
            StatusCode::InvalidArgument
        }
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
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_preload(
    label_ptr: *const u8,
    label_len: i32,
    out_handle: *mut u64,
) -> StatusCode {
    if label_ptr.is_null() || label_len < 0 || out_handle.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    let label_slice = unsafe { std::slice::from_raw_parts(label_ptr, label_len as usize) };
    let label_str = match std::str::from_utf8(label_slice) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("label is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };
    if label_str.trim().is_empty() {
        set_last_error("label cannot be empty");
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

        let group = server.preload(label_str);
        let ffi_handle = acacia_scripting_core::ffi::async_ops::alloc_handle();
        group_handles().insert(ffi_handle, group);
        unsafe { *out_handle = ffi_handle };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Load all assets in a content group by group ID.
/// Returns a group handle via `out_handle`.
///
/// # Safety
///
/// `out_handle` must point to a writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_load_group(
    group_id: u32,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("invalid arguments");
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

        let group = server.load_group(GroupId(group_id));
        let ffi_handle = acacia_scripting_core::ffi::async_ops::alloc_handle();
        group_handles().insert(ffi_handle, group);
        unsafe { *out_handle = ffi_handle };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
