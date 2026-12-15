use acacia_scripting_core::abi::{copy_truncating, query_out_slice};
use acacia_scripting_core::assets::{
    add_asset_ref, handle_error_message, handle_progress, handle_state, release_asset_handle,
};
use acacia_scripting_core::{StatusCode, report};

use super::{asset_failed, asset_status};

/// Get the loading state of an asset handle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_handle_state(handle: u64) -> u8 {
    acacia_scripting_core::abi::guard(|| match handle_state(handle) {
        Ok(state) => state as u8,
        Err(error) => {
            asset_failed(error.into());
            u8::MAX
        }
    })
}

/// Get the loading progress of an asset or group handle (0.0 to 1.0).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_handle_progress(handle: u64) -> f32 {
    acacia_scripting_core::abi::guard(|| match handle_progress(handle) {
        Ok(progress) => progress,
        Err(error) => {
            asset_failed(error.into());
            -1.0
        }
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
/// `out_ptr` is null or points to `out_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_handle_error(handle: u64, out_ptr: *mut u8, out_len: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `out_len` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_ptr, out_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return -1;
            }
        };

        match handle_error_message(handle) {
            Ok(None) => 0,
            Ok(Some(message)) => copy_truncating(out, message.as_bytes()).required as i32,
            Err(error) => {
                asset_failed(error.into());
                -1
            }
        }
    })
}

/// Release an asset handle, decrementing its reference count.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_handle_release(handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| match release_asset_handle(handle) {
        Ok(()) => StatusCode::Ok,
        Err(error) => asset_status(error.into()),
    })
}

/// Add a reference to an asset handle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_handle_add_ref(handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| match add_asset_ref(handle) {
        Ok(()) => StatusCode::Ok,
        Err(error) => asset_status(error.into()),
    })
}
