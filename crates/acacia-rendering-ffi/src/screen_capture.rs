use acacia_ffi_abi::{ArgError, Out, copy_truncating, out_slice};
use acacia_gpu::{FinalizeOutcome, GpuDevice, ReadbackError, ReadbackHandle, ReadbackRegistry};
use acacia_render::ScreenCaptureRequests;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{StatusCode, report};

use crate::readback_error::{readback_call, write_readback_status};

/// Ask for a capture of the next frame rendered to the screen. The capture
/// is a readback the screen-capture calls below poll, read and release.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_screen_capture_request(out_handle: Out<'_, u64>) -> StatusCode {
    readback_call(|| {
        if out_handle.is_null() {
            return Ok(report("out_handle", ArgError::Null { len: None }));
        }
        in_world(with_world_mut(|world| {
            let Some(mut readbacks) = world.remove_resource::<ReadbackRegistry>() else {
                return Err(ReadbackError::ReadbackUnavailable);
            };
            let requested = match world.get_resource_mut::<ScreenCaptureRequests>() {
                Some(mut requests) => {
                    out_handle.write(requests.request(&mut readbacks).value());
                    Ok(StatusCode::Ok)
                }
                None => Err(ReadbackError::ReadbackUnavailable),
            };
            world.insert_resource(readbacks);
            requested
        }))
    })
}

/// Poll a screen capture (0=Pending, 1=Done, 2=Failed), with the
/// `ReadbackError` of a failed one, and 255 for any other.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_screen_capture_poll(
    handle: u64,
    out_status: Out<'_, u8>,
    out_error: Out<'_, u8>,
) -> StatusCode {
    readback_call(|| {
        if out_status.is_null() {
            return Ok(report("out_status", ArgError::Null { len: None }));
        }
        if out_error.is_null() {
            return Ok(report("out_error", ArgError::Null { len: None }));
        }
        in_world(with_world_mut(|world| {
            let gpu = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone());
            let mut readbacks = world
                .get_resource_mut::<ReadbackRegistry>()
                .ok_or(ReadbackError::ReadbackUnavailable)?;
            let status = readbacks
                .poll(readback_handle(handle), gpu.as_ref())
                .ok_or(ReadbackError::AlreadyReleased)?;
            write_readback_status(status, out_status, out_error);
            Ok(StatusCode::Ok)
        }))
    })
}

/// The width and height of the frame a screen capture copied, known once a
/// frame has taken the capture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_screen_capture_size(
    handle: u64,
    out_width: Out<'_, u32>,
    out_height: Out<'_, u32>,
) -> StatusCode {
    readback_call(|| {
        if out_width.is_null() {
            return Ok(report("out_width", ArgError::Null { len: None }));
        }
        if out_height.is_null() {
            return Ok(report("out_height", ArgError::Null { len: None }));
        }
        in_world(with_world(|world| {
            let readbacks = world
                .get_resource::<ReadbackRegistry>()
                .ok_or(ReadbackError::ReadbackUnavailable)?;
            let (width, height) = readbacks.image_size(readback_handle(handle))?;
            out_width.write(width);
            out_height.write(height);
            Ok(StatusCode::Ok)
        }))
    })
}

/// Copy a finished screen capture, tight RGBA8 rows from the top, into
/// `out_ptr`, as much of it as fits.
///
/// # Safety
///
/// `out_ptr` points to `buf_len` writable bytes, or `buf_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_screen_capture_get_data(handle: u64, out_ptr: *mut u8, buf_len: i32) -> StatusCode {
    readback_call(|| {
        // SAFETY: C# passes `out_ptr` as `buf_len` writable bytes.
        let out = match unsafe { out_slice(out_ptr, buf_len) } {
            Ok(out) => out,
            Err(err) => return Ok(report("out_ptr", err)),
        };
        in_world(with_world(|world| {
            let readbacks = world
                .get_resource::<ReadbackRegistry>()
                .ok_or(ReadbackError::ReadbackUnavailable)?;
            let _ = copy_truncating(out, readbacks.get_data(readback_handle(handle))?);
            Ok(StatusCode::Ok)
        }))
    })
}

/// Release a screen capture, freeing its pixels. A capture released before a
/// frame takes it is never taken. When called on a thread with no bound world
/// (such as the CLR finalizer thread), queues the handle on its owning
/// registry's `DroppedHandles`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_screen_capture_release(handle: u64) -> StatusCode {
    readback_call(|| {
        let released = with_world_mut(|world| {
            let mut readbacks = world
                .get_resource_mut::<ReadbackRegistry>()
                .ok_or(ReadbackError::ReadbackUnavailable)?;
            if readbacks.release(readback_handle(handle)) {
                Ok(StatusCode::Ok)
            } else {
                Err(ReadbackError::AlreadyReleased)
            }
        });
        released.unwrap_or_else(|| {
            match ReadbackHandle::from_bits(handle)
                .map(ReadbackRegistry::queue_finalized)
                .unwrap_or(FinalizeOutcome::Unknown)
            {
                FinalizeOutcome::Queued | FinalizeOutcome::WorldDropped => Ok(StatusCode::Ok),
                FinalizeOutcome::Unknown => in_world(None),
            }
        })
    })
}

fn readback_handle(bits: u64) -> ReadbackHandle {
    ReadbackHandle::from_bits(bits).unwrap_or(ReadbackHandle::PLACEHOLDER)
}

/// What a call did in the bound world, or the status of a call without one.
fn in_world(called: Option<Result<StatusCode, ReadbackError>>) -> Result<StatusCode, ReadbackError> {
    called.unwrap_or_else(|| {
        set_last_error("no world pointer set");
        Ok(StatusCode::InternalError)
    })
}

#[cfg(test)]
#[path = "tests/screen_capture/mod.rs"]
mod tests;
