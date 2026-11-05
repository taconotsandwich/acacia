use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::{
    add_asset_ref, handle_error_message, handle_progress, handle_state, release_asset_handle,
};
use acacia_scripting_core::error_buffer::set_last_error;

use super::{asset_failed, asset_status, copy_utf8};

/// Get the loading state of an asset handle.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_handle_state(handle: u64) -> u8 {
    match handle_state(handle) {
        Ok(state) => state as u8,
        Err(error) => {
            asset_failed(error.into());
            u8::MAX
        }
    }
}

/// Get the loading progress of an asset or group handle (0.0 to 1.0).
#[unsafe(no_mangle)]
pub extern "C" fn acacia_handle_progress(handle: u64) -> f32 {
    match handle_progress(handle) {
        Ok(progress) => progress,
        Err(error) => {
            asset_failed(error.into());
            -1.0
        }
    }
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_handle_error(handle: u64, out_ptr: *mut u8, out_len: i32) -> i32 {
    if out_len < 0 {
        set_last_error("invalid output buffer length");
        return -1;
    }

    match handle_error_message(handle) {
        Ok(None) => 0,
        Ok(Some(message)) => unsafe { copy_utf8(&message, out_ptr, out_len) },
        Err(error) => {
            asset_failed(error.into());
            -1
        }
    }
}

/// Release an asset handle, decrementing its reference count.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_handle_release(handle: u64) -> StatusCode {
    match release_asset_handle(handle) {
        Ok(()) => StatusCode::Ok,
        Err(error) => asset_status(error.into()),
    }
}

/// Add a reference to an asset handle.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_handle_add_ref(handle: u64) -> StatusCode {
    match add_asset_ref(handle) {
        Ok(()) => StatusCode::Ok,
        Err(error) => asset_status(error.into()),
    }
}
