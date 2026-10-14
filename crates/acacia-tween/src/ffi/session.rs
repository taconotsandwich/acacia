use super::playback::boundary;
use acacia_scripting_core::{StatusCode, ffi::access::write_world};

/// Begin a managed reset, retaining the native creation guard until reset_end.
/// Recursive reset reports started=0; the outer caller retains ownership.
/// # Safety
/// `started` points to writable u8 storage.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_reset_begin(started: *mut u8) -> StatusCode {
    boundary(|| {
        if started.is_null() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller supplies writable byte storage.
        unsafe {
            started.write(0);
        }
        write_world(|world| {
            let value = crate::runtime::session::begin_reset(world);
            // SAFETY: checked caller-owned byte storage.
            unsafe {
                started.write(u8::from(value));
            }
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_reset_end() -> StatusCode {
    boundary(|| {
        write_world(|world| {
            crate::runtime::session::end_reset(world);
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}
