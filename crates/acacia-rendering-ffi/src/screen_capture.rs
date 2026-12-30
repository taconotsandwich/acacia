use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out, copy_truncating, out_slice};
use acacia_gpu::{FinalizeOutcome, GpuDevice, ReadbackHandle, ReadbackRegistry};
use acacia_render::ScreenCaptureRequests;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{StatusCode, report};

/// Ask for a capture of the next frame rendered to the screen. The capture
/// is a readback the screen-capture calls below poll, read and release.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_screen_capture_request(out_handle: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        world_status(with_world_mut(|world| {
            let Some(mut readbacks) = world.remove_resource::<ReadbackRegistry>() else {
                return missing_render_core();
            };
            let status = match world.get_resource_mut::<ScreenCaptureRequests>() {
                Some(mut requests) => {
                    out_handle.write(requests.request(&mut readbacks).value());
                    StatusCode::Ok
                }
                None => missing_render_core(),
            };
            world.insert_resource(readbacks);
            status
        }))
    })
}

/// Poll a screen capture (0=Pending, 1=Done, 2=Error).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_screen_capture_poll(handle: u64, out_status: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_status.is_null() {
            return report("out_status", ArgError::Null { len: None });
        }
        world_status(with_world_mut(|world| {
            let gpu = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone());
            let Some(mut readbacks) = world.get_resource_mut::<ReadbackRegistry>() else {
                return missing_render_core();
            };
            match readbacks.poll(
                ReadbackHandle::from_bits(handle).unwrap_or(ReadbackHandle::PLACEHOLDER),
                gpu.as_ref(),
            ) {
                Some(status) => {
                    out_status.write(status as u8);
                    StatusCode::Ok
                }
                None => invalid_handle(),
            }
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
    acacia_ffi_abi::guard(|| {
        if out_width.is_null() {
            return report("out_width", ArgError::Null { len: None });
        }
        if out_height.is_null() {
            return report("out_height", ArgError::Null { len: None });
        }
        world_status(with_world(|world| {
            with_readbacks(world, |readbacks| {
                let handle = ReadbackHandle::from_bits(handle).unwrap_or(ReadbackHandle::PLACEHOLDER);
                if readbacks.status(handle).is_none() {
                    return invalid_handle();
                }
                let Some((width, height)) = readbacks.image_size(handle) else {
                    set_last_error("no frame has taken the screen capture yet");
                    return StatusCode::NotReady;
                };
                out_width.write(width);
                out_height.write(height);
                StatusCode::Ok
            })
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `buf_len` writable bytes.
        let out = match unsafe { out_slice(out_ptr, buf_len) } {
            Ok(out) => out,
            Err(err) => return report("out_ptr", err),
        };
        world_status(with_world(|world| {
            with_readbacks(world, |readbacks| {
                let handle = ReadbackHandle::from_bits(handle).unwrap_or(ReadbackHandle::PLACEHOLDER);
                if readbacks.status(handle).is_none() {
                    return invalid_handle();
                }
                let Some(data) = readbacks.get_data(handle) else {
                    set_last_error("the screen capture is not done");
                    return StatusCode::NotReady;
                };
                let _ = copy_truncating(out, data);
                StatusCode::Ok
            })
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
    acacia_ffi_abi::guard(|| {
        match with_world_mut(|world| {
            let Some(mut readbacks) = world.get_resource_mut::<ReadbackRegistry>() else {
                return missing_render_core();
            };
            if readbacks.release(ReadbackHandle::from_bits(handle).unwrap_or(ReadbackHandle::PLACEHOLDER)) {
                StatusCode::Ok
            } else {
                invalid_handle()
            }
        }) {
            Some(status) => status,
            None => match ReadbackHandle::from_bits(handle)
                .map(ReadbackRegistry::queue_finalized)
                .unwrap_or(FinalizeOutcome::Unknown)
            {
                FinalizeOutcome::Queued | FinalizeOutcome::WorldDropped => StatusCode::Ok,
                FinalizeOutcome::Unknown => {
                    set_last_error("no world pointer set");
                    StatusCode::InternalError
                }
            },
        }
    })
}

fn with_readbacks(world: &World, f: impl FnOnce(&ReadbackRegistry) -> StatusCode) -> StatusCode {
    match world.get_resource::<ReadbackRegistry>() {
        Some(readbacks) => f(&readbacks),
        None => missing_render_core(),
    }
}

fn world_status(status: Option<StatusCode>) -> StatusCode {
    status.unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

fn missing_render_core() -> StatusCode {
    set_last_error("screen capture requires the ScreenCaptureRequests and ReadbackRegistry resources");
    StatusCode::InternalError
}

fn invalid_handle() -> StatusCode {
    set_last_error("invalid screen capture handle");
    StatusCode::InvalidArgument
}

#[cfg(test)]
#[path = "tests/screen_capture/mod.rs"]
mod tests;
