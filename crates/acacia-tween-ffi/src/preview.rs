use super::playback::{boundary, status};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::abi::slice;
use acacia_scripting_core::{StatusCode, ffi::access::write_world};
use acacia_scripting_core::{abi::ArgError, report};
use acacia_tween::{
    TweenBindings,
    runtime::preview::{self, PreviewLease},
};
use std::sync::Arc;

/// Begin silent sampling. No callback registrations are consumed by preview.
///
/// # Safety
/// `bytes` is readable for `length` bytes; `output` is writable pointer storage.
/// The returned ownership must be released exactly once.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_preview_begin(
    bytes: *const u8,
    length: u32,
    mut output: Out<'_, *mut u8>,
) -> StatusCode {
    boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        if length == 0 || length > 16 * 1024 * 1024 {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller supplies valid output and readable bounded input.
        output.reborrow().write(core::ptr::null_mut());
        // SAFETY: caller supplies length readable bytes for this call.
        let bytes = match unsafe { slice(bytes, length) } {
            Ok(bytes) => bytes,
            Err(err) => return report("bytes", err),
        };
        let clip = match acacia_tween::wire::decode(bytes) {
            Ok(clip) => clip,
            Err(error) => return status(error),
        };
        write_world(
            |world| match preview::begin(world, &clip, &TweenBindings::new()) {
                Ok(lease) => {
                    output.write(Arc::into_raw(lease).cast_mut().cast());
                    StatusCode::Ok
                }
                Err(error) => status(error),
            },
        )
        .unwrap_or(StatusCode::InternalError)
    })
}

unsafe fn retain(pointer: *const u8) -> Option<Arc<PreviewLease>> {
    let pointer = pointer.cast::<PreviewLease>();
    if pointer.is_null() || !pointer.is_aligned() {
        return None;
    }
    // SAFETY: caller holds one unreleased ownership throughout this call.
    unsafe {
        Arc::increment_strong_count(pointer);
        Some(Arc::from_raw(pointer))
    }
}

/// # Safety
/// `preview` is a live ownership returned by preview_begin, pinned for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_preview_seek(preview: *const u8, time: f64) -> StatusCode {
    boundary(|| {
        // SAFETY: caller pins the returned ownership for the call.
        let Some(lease) = (unsafe { retain(preview) }) else {
            return StatusCode::InvalidArgument;
        };
        write_world(|world| {
            preview::seek(world, &lease, time).map_or_else(status, |()| StatusCode::Ok)
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// # Safety
/// `preview` is a live ownership returned by preview_begin, pinned for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_preview_restore(preview: *const u8) -> StatusCode {
    boundary(|| {
        // SAFETY: caller pins the returned ownership for the call.
        let Some(lease) = (unsafe { retain(preview) }) else {
            return StatusCode::InvalidArgument;
        };
        if lease.is_restored() {
            return StatusCode::Ok;
        }
        write_world(|world| {
            preview::restore(world, &lease).map_or_else(status, |()| StatusCode::Ok)
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Release from any thread. If Restore was omitted, the owning world's next
/// advance, Play, Begin, or Reset restores the surviving original fields.
///
/// # Safety
/// `preview` is null or one unreleased ownership returned by preview_begin.
/// It must not be released concurrently with use of that same ownership.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_preview_release(preview: *mut u8) -> StatusCode {
    boundary(|| {
        let pointer = preview.cast::<PreviewLease>();
        if pointer.is_null() {
            return StatusCode::Ok;
        }
        if !pointer.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: consumes exactly the ownership supplied by the caller.
        let lease = unsafe { Arc::from_raw(pointer) };
        lease.abandon();
        StatusCode::Ok
    })
}
