use acacia_ecs::World;
use acacia_gpu::compute_buffer::{ComputeBufferEntry, ComputeBufferRegistry, ComputeBufferType};
use acacia_gpu::readback::{ReadbackRegistry, ReadbackRequest};
use acacia_rendering_ffi::gpu_resources::{GpuResourcesMask, RemovedGpuResources};
use acacia_rhi::Handle;
use acacia_scripting_core::abi::{ArgError, Out, copy_truncating, out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{StatusCode, report};

fn take_compute_buffer_gpu_resources(world: &mut World, include_gpu: bool) -> RemovedGpuResources<'_> {
    RemovedGpuResources::take(world, GpuResourcesMask::new().with_buffers(true).with_gpu(include_gpu))
}

fn sync_compute_buffer_to_cpu_in_world(world: &mut World, handle: Handle<ComputeBufferEntry>) -> Result<(), String> {
    let gpu_resources = take_compute_buffer_gpu_resources(world, true);
    let world = &mut *gpu_resources.world;
    if let (Some(gpu), Some(buffer_store)) = (gpu_resources.gpu.as_ref(), gpu_resources.buffers.as_ref()) {
        world
            .resource_mut::<ComputeBufferRegistry>()
            .sync_gpu_to_cpu(handle, gpu, buffer_store)
            .map(|_| ())
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// ComputeBuffer FFI
// ---------------------------------------------------------------------------

/// Create a new compute buffer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_buffer_create(
    count: i32,
    stride: i32,
    buffer_type: i32,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        if count <= 0 || stride <= 0 {
            set_last_error("count and stride must be positive");
            return StatusCode::InvalidArgument;
        }
        let bt = match ComputeBufferType::from_u8(buffer_type as u8) {
            Some(t) => t,
            None => {
                set_last_error("invalid buffer type");
                return StatusCode::InvalidArgument;
            }
        };

        match with_world_mut(|world| {
            let reg = world.resource_mut::<ComputeBufferRegistry>();
            match reg.create(count as u32, stride as u32, bt) {
                Some(handle) => {
                    out_handle.write(handle.to_bits());
                    StatusCode::Ok
                }
                None => {
                    set_last_error("failed to create compute buffer");
                    StatusCode::InvalidArgument
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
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
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `data_ptr` as `data_len` readable bytes.
        let data = match unsafe { slice(data_ptr, data_len) } {
            Ok(data) => data,
            Err(err) => return report("data_ptr", err),
        };

        match with_world_mut(|world| {
            let reg = world.resource_mut::<ComputeBufferRegistry>();
            let h: Handle<ComputeBufferEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            if reg.set_data(h, data) {
                StatusCode::Ok
            } else {
                set_last_error("invalid handle or data size mismatch");
                StatusCode::InvalidArgument
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Get the data of a compute buffer, copying as much as fits in `out_ptr`.
///
/// # Safety
///
/// `out_ptr` points to `buf_len` writable bytes, or `buf_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_buffer_get_data(handle: u64, out_ptr: *mut u8, buf_len: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `buf_len` writable bytes.
        let out = match unsafe { out_slice(out_ptr, buf_len) } {
            Ok(out) => out,
            Err(err) => return report("out_ptr", err),
        };

        match with_world_mut(|world| {
            let h: Handle<ComputeBufferEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            if let Err(err) = sync_compute_buffer_to_cpu_in_world(world, h) {
                set_last_error(&format!("failed to synchronize compute buffer: {err}"));
                return StatusCode::InternalError;
            }
            let reg = world.resource::<ComputeBufferRegistry>();
            match reg.get_data(h) {
                Some(data) => {
                    let _ = copy_truncating(out, data);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("invalid compute buffer handle");
                    StatusCode::InvalidArgument
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Get the element count of a compute buffer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_buffer_get_count(handle: u64, out_count: Out<'_, i32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let reg = world.resource::<ComputeBufferRegistry>();
            let h: Handle<ComputeBufferEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            match reg.get(h) {
                Some(entry) => {
                    out_count.write(entry.count as i32);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("invalid compute buffer handle");
                    StatusCode::InvalidArgument
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Get the stride of a compute buffer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_buffer_get_stride(handle: u64, out_stride: Out<'_, i32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_stride.is_null() {
            return report("out_stride", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let reg = world.resource::<ComputeBufferRegistry>();
            let h: Handle<ComputeBufferEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            match reg.get(h) {
                Some(entry) => {
                    out_stride.write(entry.stride as i32);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("invalid compute buffer handle");
                    StatusCode::InvalidArgument
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Destroy a compute buffer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_buffer_destroy(handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        match with_world_mut(|world| {
            let h: Handle<ComputeBufferEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            let mut gpu_resources = take_compute_buffer_gpu_resources(world, false);
            let world = &mut *gpu_resources.world;
            let destroyed = {
                let reg = world.resource_mut::<ComputeBufferRegistry>();
                if let Some(buffer_store) = gpu_resources.buffers.as_mut() {
                    reg.destroy_with_gpu_buffer(h, buffer_store)
                } else {
                    reg.destroy(h)
                }
            };
            if destroyed {
                StatusCode::Ok
            } else {
                set_last_error("invalid compute buffer handle");
                StatusCode::InvalidArgument
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

// ---------------------------------------------------------------------------
// AsyncGPUReadback FFI
// ---------------------------------------------------------------------------

/// Request a readback from a compute buffer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_readback_request_buffer(buffer_handle: u64, out_handle: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }

        match with_world_mut(|world| {
            let buf_h: Handle<ComputeBufferEntry> = Handle::from_bits(buffer_handle).unwrap_or(Handle::PLACEHOLDER);
            if world.resource::<ComputeBufferRegistry>().get(buf_h).is_none() {
                set_last_error("invalid compute buffer handle");
                return StatusCode::InvalidArgument;
            }
            let mut gpu_resources = take_compute_buffer_gpu_resources(world, true);
            let world = &mut *gpu_resources.world;
            let (Some(gpu), Some(buffer_store)) = (gpu_resources.gpu.as_ref(), gpu_resources.buffers.as_mut()) else {
                set_last_error("GPU readback requires GpuDevice and BufferStore resources");
                return StatusCode::InternalError;
            };
            let (gpu_buffer, size) = {
                let buf_reg = world.resource_mut::<ComputeBufferRegistry>();
                let Some(size) = buf_reg.get(buf_h).map(|entry| entry.data.len() as u64) else {
                    set_last_error("invalid compute buffer handle");
                    return StatusCode::InvalidArgument;
                };
                let Some(gpu_buffer) = buf_reg.ensure_gpu_buffer(buf_h, gpu, buffer_store) else {
                    set_last_error("invalid compute buffer handle");
                    return StatusCode::InvalidArgument;
                };
                (gpu_buffer, size)
            };
            let source = match buffer_store.get(gpu_buffer) {
                Ok(source) => source,
                Err(err) => {
                    set_last_error(&format!("invalid GPU buffer handle: {err}"));
                    return StatusCode::InternalError;
                }
            };
            let handle = world
                .resource_mut::<ReadbackRegistry>()
                .request_gpu_buffer(gpu, source, size);
            out_handle.write(handle.to_bits());
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Poll the status of a readback request.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_readback_poll(handle: u64, out_status: Out<'_, u8>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_status.is_null() {
            return report("out_status", ArgError::Null { len: None });
        }

        match with_world_mut(|world| {
            let gpu_resources = take_compute_buffer_gpu_resources(world, true);
            let world = &mut *gpu_resources.world;
            let reg = world.resource_mut::<ReadbackRegistry>();
            let h: Handle<ReadbackRequest> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            match reg.poll(h, gpu_resources.gpu.as_ref()) {
                Some(status) => {
                    out_status.write(status as u8);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("invalid readback handle");
                    StatusCode::InvalidArgument
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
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
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `buf_len` writable bytes.
        let out = match unsafe { out_slice(out_ptr, buf_len) } {
            Ok(out) => out,
            Err(err) => return report("out_ptr", err),
        };

        match with_world(|world| {
            let reg = world.resource::<ReadbackRegistry>();
            let h: Handle<ReadbackRequest> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            match reg.get_data(h) {
                Some(data) => {
                    let _ = copy_truncating(out, data);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("readback not ready or invalid handle");
                    StatusCode::InvalidArgument
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Release a readback request, freeing its data.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_readback_release(handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        match with_world_mut(|world| {
            let reg = world.resource_mut::<ReadbackRegistry>();
            let h: Handle<ReadbackRequest> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            if reg.release(h) {
                StatusCode::Ok
            } else {
                set_last_error("invalid readback handle");
                StatusCode::InvalidArgument
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
