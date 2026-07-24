use acacia_loader::handle::HandleState;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::StatusCode;

use super::{asset_handles, copy_utf8, group_handles, release_asset_handle};

/// Get the loading state of an asset handle.
#[no_mangle]
pub extern "C" fn acacia_handle_state(handle: u64) -> u8 {
    match asset_handles().get(&handle) {
        Some(h) => h.handle().state() as u8,
        None => {
            set_last_error("invalid asset handle");
            u8::MAX
        }
    }
}

/// Get the loading progress of an asset or group handle (0.0 to 1.0).
#[no_mangle]
pub extern "C" fn acacia_handle_progress(handle: u64) -> f32 {
    if let Some(asset) = asset_handles().get(&handle) {
        return if asset.handle().state() == HandleState::Loaded {
            1.0
        } else {
            0.0
        };
    }

    group_handles()
        .get(&handle)
        .map(|g| g.progress())
        .unwrap_or_else(|| {
            set_last_error("invalid asset or group handle");
            -1.0
        })
}

/// Get the loading error message for an asset handle.
///
/// Returns the required UTF-8 byte length. If `out_ptr` is null or `out_len`
/// is zero, no bytes are written. Returns 0 when the handle has no error and
/// -1 when the handle is invalid.
///
/// # Safety
///
/// When non-null, `out_ptr` must point to at least `out_len` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_handle_error(handle: u64, out_ptr: *mut u8, out_len: i32) -> i32 {
    if out_len < 0 {
        set_last_error("invalid output buffer length");
        return -1;
    }

    let Some(asset) = asset_handles().get(&handle) else {
        set_last_error("invalid asset handle");
        return -1;
    };

    let Some(message) = asset.error_message() else {
        return 0;
    };
    unsafe { copy_utf8(&message, out_ptr, out_len) }
}

/// Release an asset handle, decrementing its reference count.
#[no_mangle]
pub extern "C" fn acacia_handle_release(handle: u64) -> StatusCode {
    release_asset_handle(handle)
}

/// Add a reference to an asset handle.
#[no_mangle]
pub extern "C" fn acacia_handle_add_ref(handle: u64) -> StatusCode {
    let Some(entry) = asset_handles().get(&handle) else {
        set_last_error("invalid asset handle");
        return StatusCode::InvalidArgument;
    };

    if !entry.add_ref() {
        set_last_error("asset handle is released or reference count overflowed");
        return StatusCode::InternalError;
    }
    StatusCode::Ok
}
