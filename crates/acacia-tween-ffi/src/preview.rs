use std::sync::Arc;

use super::playback::{boundary, status};
use acacia_scripting_core::abi::{ArgError, Out, SyncHandleTable, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, ffi::access::write_world, report};
use acacia_tween::{
    TweenBindings, TweenError,
    runtime::preview::{self, PreviewLease},
};

static PREVIEWS: SyncHandleTable<Arc<PreviewLease>> = SyncHandleTable::new();

/// Begin silent sampling. No callback registrations are consumed by preview.
///
/// # Safety
/// `bytes` is readable for `length` bytes. The returned handle must be
/// released exactly once.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_preview_begin(
    bytes: *const u8,
    length: u32,
    mut output: Out<'_, u64>,
) -> StatusCode {
    boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        if length == 0 || length > 16 * 1024 * 1024 {
            return StatusCode::InvalidArgument;
        }
        output.reborrow().write(0);
        // SAFETY: caller supplies length readable bytes for this call.
        let bytes = match unsafe { slice(bytes, length) } {
            Ok(bytes) => bytes,
            Err(err) => return report("bytes", err),
        };
        let clip = match acacia_tween::wire::decode(bytes) {
            Ok(clip) => clip,
            Err(error) => return status(error),
        };
        write_world(|world| match preview::begin(world, &clip, &TweenBindings::new()) {
            Ok(lease) => {
                let Some(handle) = PREVIEWS.insert(Arc::clone(&lease)) else {
                    lease.abandon();
                    return status(TweenError::CapacityExceeded);
                };
                output.write(handle);
                StatusCode::Ok
            }
            Err(error) => status(error),
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Seek a live preview lease to `time` seconds.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_preview_seek(preview: u64, time: f64) -> StatusCode {
    boundary(|| {
        let lease = match PREVIEWS.with_checked(preview, "tween preview", Arc::clone) {
            Ok(lease) => lease,
            Err(err) => return err.into(),
        };
        write_world(|world| preview::seek(world, &lease, time).map_or_else(status, |()| StatusCode::Ok))
            .unwrap_or(StatusCode::InternalError)
    })
}

/// Restore the original values recorded by a live preview lease.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_preview_restore(preview: u64) -> StatusCode {
    boundary(|| {
        let lease = match PREVIEWS.with_checked(preview, "tween preview", Arc::clone) {
            Ok(lease) => lease,
            Err(err) => return err.into(),
        };
        if lease.is_restored() {
            return StatusCode::Ok;
        }
        write_world(|world| preview::restore(world, &lease).map_or_else(status, |()| StatusCode::Ok))
            .unwrap_or(StatusCode::InternalError)
    })
}

/// Release from any thread. If Restore was omitted, the owning world's next
/// advance, Play, Begin, or Reset restores the surviving original fields.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_preview_release(preview: u64) -> StatusCode {
    boundary(|| {
        if preview == 0 {
            set_last_error("null tween preview handle");
            return StatusCode::InvalidArgument;
        }
        match PREVIEWS.remove(preview) {
            Some(lease) => {
                lease.abandon();
                StatusCode::Ok
            }
            None => {
                set_last_error(&format!("tween preview handle {preview} is not live"));
                StatusCode::InvalidHandle
            }
        }
    })
}
