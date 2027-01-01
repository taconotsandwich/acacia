use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out, copy_truncating, out_slice, slice};
use acacia_gpu::compute_buffer::{ComputeBufferEntry, ComputeBufferHandle, ComputeBufferRegistry, ComputeDataError};
use acacia_gpu::readback::{
    BufferReadbackQueue, ReadbackHandle, ReadbackRegistry, TextureReadbackQueue, check_texture_readback,
};
use acacia_gpu::runtime_render_texture::{RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry};
use acacia_gpu::{FinalizeOutcome, ReadbackError};
use acacia_rendering_ffi::gpu_resources::{GpuResourcesMask, RemovedGpuResources};
use acacia_rendering_ffi::readback_error::{readback_call, write_readback_status};
use acacia_rhi::Handle;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{StatusCode, report};

use super::errors::{BufferCallError, buffer_call, in_world};

fn buffer_handle(bits: u64) -> ComputeBufferHandle {
    Handle::from_bits(bits).unwrap_or(Handle::PLACEHOLDER)
}

fn readback_handle(bits: u64) -> ReadbackHandle {
    Handle::from_bits(bits).unwrap_or(Handle::PLACEHOLDER)
}

fn take_compute_buffer_gpu_resources(world: &mut World, include_gpu: bool) -> RemovedGpuResources<'_> {
    RemovedGpuResources::take(world, GpuResourcesMask::new().with_buffers(true).with_gpu(include_gpu))
}

/// Bring what the GPU wrote to compute buffer `handle` back to its CPU data,
/// waiting for the GPU. Nothing to bring back in a world without a GPU.
fn sync_compute_buffer_to_cpu_in_world(world: &mut World, handle: ComputeBufferHandle) -> Result<(), ReadbackError> {
    let gpu_resources = take_compute_buffer_gpu_resources(world, true);
    let world = &mut *gpu_resources.world;
    if let (Some(gpu), Some(buffer_store)) = (gpu_resources.gpu.as_ref(), gpu_resources.buffers.as_ref()) {
        world
            .get_resource_mut::<ComputeBufferRegistry>()
            .ok_or(ReadbackError::ReadbackUnavailable)?
            .sync_gpu_to_cpu(handle, gpu, buffer_store)
            .map_err(|_| ReadbackError::GpuFailure)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// ComputeBuffer FFI
// ---------------------------------------------------------------------------

/// Create a new compute buffer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_buffer_create(count: i32, stride: i32, out_handle: Out<'_, u64>) -> StatusCode {
    buffer_call(|| {
        if out_handle.is_null() {
            return Ok(report("out_handle", ArgError::Null { len: None }));
        }
        let [count, stride] = [count, stride].map(|size| u32::try_from(size).unwrap_or(0));
        in_world(with_world_mut(|world| {
            let handle = world
                .get_resource_mut::<ComputeBufferRegistry>()
                .ok_or(BufferCallError::MissingRegistry)?
                .create(count, stride)
                .ok_or(BufferCallError::InvalidSize)?;
            out_handle.write(handle.value());
            Ok(StatusCode::Ok)
        }))
    })
}

/// Set the data of a compute buffer.
///
/// # Safety
///
/// `data_ptr` points to `data_len` readable bytes, or `data_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_buffer_set_data(handle: u64, data_ptr: *const u8, data_len: i32) -> StatusCode {
    buffer_call(|| {
        // SAFETY: C# passes `data_ptr` as `data_len` readable bytes.
        let data = match unsafe { slice(data_ptr, data_len) } {
            Ok(data) => data,
            Err(err) => return Ok(report("data_ptr", err)),
        };
        in_world(with_world_mut(|world| {
            world
                .get_resource_mut::<ComputeBufferRegistry>()
                .ok_or(BufferCallError::MissingRegistry)?
                .set_data(buffer_handle(handle), data)?;
            Ok(StatusCode::Ok)
        }))
    })
}

/// Get the data of a compute buffer, copying as much as fits in `out_ptr`.
/// It is a readback that waits, and fails as one.
///
/// # Safety
///
/// `out_ptr` points to `buf_len` writable bytes, or `buf_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_buffer_get_data(handle: u64, out_ptr: *mut u8, buf_len: i32) -> StatusCode {
    readback_call(|| {
        // SAFETY: C# passes `out_ptr` as `buf_len` writable bytes.
        let out = match unsafe { out_slice(out_ptr, buf_len) } {
            Ok(out) => out,
            Err(err) => return Ok(report("out_ptr", err)),
        };
        in_world(with_world_mut(|world| {
            let handle = buffer_handle(handle);
            sync_compute_buffer_to_cpu_in_world(world, handle)?;
            let buffers = world
                .get_resource::<ComputeBufferRegistry>()
                .ok_or(ReadbackError::ReadbackUnavailable)?;
            let _ = copy_truncating(out, buffers.get_data(handle).ok_or(ReadbackError::SourceDestroyed)?);
            Ok(StatusCode::Ok)
        }))
    })
}

/// Write what `read` takes from the entry of compute buffer `handle`.
fn read_entry(
    handle: u64,
    name: &'static str,
    out: Out<'_, i32>,
    read: impl FnOnce(&ComputeBufferEntry) -> u32,
) -> StatusCode {
    buffer_call(|| {
        if out.is_null() {
            return Ok(report(name, ArgError::Null { len: None }));
        }
        in_world(with_world(|world| {
            let buffers = world
                .get_resource::<ComputeBufferRegistry>()
                .ok_or(BufferCallError::MissingRegistry)?;
            let entry = buffers
                .get(buffer_handle(handle))
                .ok_or(ComputeDataError::InvalidBufferHandle)?;
            out.write(read(entry) as i32);
            Ok(StatusCode::Ok)
        }))
    })
}

/// Get the element count of a compute buffer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_buffer_get_count(handle: u64, out_count: Out<'_, i32>) -> StatusCode {
    read_entry(handle, "out_count", out_count, |entry| entry.count)
}

/// Get the stride of a compute buffer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_buffer_get_stride(handle: u64, out_stride: Out<'_, i32>) -> StatusCode {
    read_entry(handle, "out_stride", out_stride, |entry| entry.stride)
}

/// Destroy a compute buffer at the next `ComputeRelease`, keeping it alive
/// for any queued readback or dispatch submitted earlier in the same frame.
/// When called on a thread with no bound world (such as the CLR finalizer
/// thread), queues the handle on its owning registry's `DroppedHandles`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_buffer_destroy(handle: u64) -> StatusCode {
    buffer_call(|| {
        let destroyed = with_world(|world| {
            let buffers = world
                .get_resource::<ComputeBufferRegistry>()
                .ok_or(BufferCallError::MissingRegistry)?;
            let buffer = buffer_handle(handle);
            if buffers.get(buffer).is_none() {
                return Err(ComputeDataError::InvalidBufferHandle.into());
            }
            buffers.dropped_handles().push(buffer);
            Ok(StatusCode::Ok)
        });
        destroyed.unwrap_or_else(|| {
            match Handle::from_bits(handle)
                .map(ComputeBufferRegistry::queue_finalized)
                .unwrap_or(FinalizeOutcome::Unknown)
            {
                FinalizeOutcome::Queued | FinalizeOutcome::WorldDropped => Ok(StatusCode::Ok),
                FinalizeOutcome::Unknown => in_world(None),
            }
        })
    })
}

// ---------------------------------------------------------------------------
// AsyncGpuReadback FFI
// ---------------------------------------------------------------------------

/// Request a readback from a compute buffer, queued for `Phase::PostRender`
/// after this frame's compute dispatches and render passes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_readback_request_buffer(buffer: u64, out_handle: Out<'_, u64>) -> StatusCode {
    readback_call(|| {
        if out_handle.is_null() {
            return Ok(report("out_handle", ArgError::Null { len: None }));
        }
        in_world(with_world_mut(|world| {
            let buffer = buffer_handle(buffer);
            let live = world
                .get_resource::<ComputeBufferRegistry>()
                .ok_or(ReadbackError::ReadbackUnavailable)?
                .get(buffer)
                .is_some();
            if !live {
                return Err(ReadbackError::SourceDestroyed);
            }
            if world.get_resource::<BufferReadbackQueue>().is_none() {
                return Err(ReadbackError::ReadbackUnavailable);
            }
            let handle = world
                .get_resource_mut::<ReadbackRegistry>()
                .ok_or(ReadbackError::ReadbackUnavailable)?
                .request_pending();
            world
                .resource_mut::<BufferReadbackQueue>()
                .enqueue_registry(buffer, handle);
            out_handle.write(handle.value());
            Ok(StatusCode::Ok)
        }))
    })
}

/// Request an async GPU-to-CPU readback from a [`RuntimeRenderTexture`], queued for
/// `Phase::PostRender` after this frame's compute dispatches and rendering.
///
/// Writes the readback handle to `out_handle` and the tightly packed byte
/// length (`width * height * bytes_per_pixel`) to `out_byte_length`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_readback_request_texture(
    runtime_render_texture_handle: u64,
    out_handle: Out<'_, u64>,
    out_byte_length: Out<'_, i32>,
) -> StatusCode {
    readback_call(|| {
        if out_handle.is_null() {
            return Ok(report("out_handle", ArgError::Null { len: None }));
        }
        if out_byte_length.is_null() {
            return Ok(report("out_byte_length", ArgError::Null { len: None }));
        }
        in_world(with_world_mut(|world| {
            let texture: Handle<RuntimeRenderTextureEntry> =
                Handle::from_bits(runtime_render_texture_handle).unwrap_or(Handle::PLACEHOLDER);
            let byte_length = {
                let render_textures = world
                    .get_resource::<RuntimeRenderTextureRegistry>()
                    .ok_or(ReadbackError::ReadbackUnavailable)?;
                check_texture_readback(render_textures.get(texture).ok_or(ReadbackError::SourceDestroyed)?)?
            };
            if world.get_resource::<TextureReadbackQueue>().is_none() {
                return Err(ReadbackError::ReadbackUnavailable);
            }
            let handle = world
                .get_resource_mut::<ReadbackRegistry>()
                .ok_or(ReadbackError::ReadbackUnavailable)?
                .request_pending();
            world
                .resource_mut::<TextureReadbackQueue>()
                .enqueue_registry(texture, handle);
            out_handle.write(handle.value());
            out_byte_length.write(byte_length as i32);
            Ok(StatusCode::Ok)
        }))
    })
}

/// Poll a readback request (0=Pending, 1=Done, 2=Failed), with the
/// `ReadbackError` of a failed one, and 255 for any other.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_readback_poll(handle: u64, out_status: Out<'_, u8>, out_error: Out<'_, u8>) -> StatusCode {
    readback_call(|| {
        if out_status.is_null() {
            return Ok(report("out_status", ArgError::Null { len: None }));
        }
        if out_error.is_null() {
            return Ok(report("out_error", ArgError::Null { len: None }));
        }
        in_world(with_world_mut(|world| {
            let gpu_resources = take_compute_buffer_gpu_resources(world, true);
            let world = &mut *gpu_resources.world;
            let status = world
                .get_resource_mut::<ReadbackRegistry>()
                .ok_or(ReadbackError::ReadbackUnavailable)?
                .poll(readback_handle(handle), gpu_resources.gpu.as_ref())
                .ok_or(ReadbackError::AlreadyReleased)?;
            write_readback_status(status, out_status, out_error);
            Ok(StatusCode::Ok)
        }))
    })
}

/// Get the data from a completed readback request, copying as much as fits
/// in `out_ptr`.
///
/// # Safety
///
/// `out_ptr` points to `buf_len` writable bytes, or `buf_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_readback_get_data(handle: u64, out_ptr: *mut u8, buf_len: i32) -> StatusCode {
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

/// Release a readback request, freeing its data. When called on a thread with
/// no bound world (such as the CLR finalizer thread), queues the handle on its
/// owning registry's `DroppedHandles`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_readback_release(handle: u64) -> StatusCode {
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
            match Handle::from_bits(handle)
                .map(ReadbackRegistry::queue_finalized)
                .unwrap_or(FinalizeOutcome::Unknown)
            {
                FinalizeOutcome::Queued | FinalizeOutcome::WorldDropped => Ok(StatusCode::Ok),
                FinalizeOutcome::Unknown => in_world(None),
            }
        })
    })
}
