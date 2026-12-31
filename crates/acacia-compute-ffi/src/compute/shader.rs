use acacia_ffi_abi::{ArgError, Out, utf8};
use acacia_gpu::FinalizeOutcome;
use acacia_gpu::compute_buffer::{ComputeBufferEntry, ComputeBufferRegistry};
use acacia_gpu::compute_shader::dispatch::{
    ComputeDispatchQueue, ComputeDispatchSize, PendingDispatch, check_indirect_arguments,
};
use acacia_gpu::compute_shader::{ComputeShaderEntry, ComputeShaderRegistry};
use acacia_rendering_ffi::gpu_resources::{GpuResourcesMask, RemovedGpuResources};
use acacia_rhi::Handle;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{StatusCode, report};
use acacia_shader::engine::shader_compute_package;
use acacia_shader::{Shader, ShaderVariantCache};

use acacia_scripting_core::assets::loaded_asset;

/// Instantiate a mutable compute-shader binding state from a loaded baked shader asset.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_instantiate(asset_handle: u64, out_handle: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if asset_handle == 0 {
            set_last_error("invalid compute shader asset arguments");
            return StatusCode::InvalidArgument;
        }
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let Some(asset) = loaded_asset::<Shader>(asset_handle) else {
            set_last_error("handle is not a loaded baked shader asset");
            return StatusCode::InvalidArgument;
        };

        match with_world_mut(|world| {
            let package = {
                let Some(cache) = world.get_resource::<ShaderVariantCache>() else {
                    set_last_error("baked shader library missing");
                    return StatusCode::InternalError;
                };
                match shader_compute_package(&asset, cache.library()) {
                    Ok(package) => package,
                    Err(error) => {
                        set_last_error(&error.to_string());
                        return StatusCode::InvalidArgument;
                    }
                }
            };
            if world.get_resource::<ComputeShaderRegistry>().is_none() {
                set_last_error("compute shader registry missing");
                return StatusCode::InternalError;
            }

            let mut gpu_resources =
                RemovedGpuResources::take(world, GpuResourcesMask::new().with_gpu(true).with_shader_modules(true));
            let world = &mut *gpu_resources.world;
            let Some(gpu) = gpu_resources.gpu.as_ref() else {
                set_last_error("GPU device missing");
                return StatusCode::InternalError;
            };
            let Some(shader_modules) = gpu_resources.shader_modules.as_mut() else {
                set_last_error("shader module store missing");
                return StatusCode::InternalError;
            };
            let mut registry = world.resource_mut::<ComputeShaderRegistry>();
            match registry.load_package(package, gpu, shader_modules) {
                Ok(handle) => {
                    out_handle.write(handle.value());
                    StatusCode::Ok
                }
                Err(error) => {
                    set_last_error(&error.to_string());
                    StatusCode::InternalError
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

/// Find a kernel index by entry point name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_shader_find_kernel(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    out_index: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out_index.is_null() {
            return report("out_index", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let reg = world.resource::<ComputeShaderRegistry>();
            let h: Handle<ComputeShaderEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            match reg.find_kernel(h, name) {
                Some(idx) => {
                    out_index.write(idx as i32);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("kernel not found");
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

/// Queue `size` for kernel `kernel_index` of compute shader `handle`, after
/// the checks every dispatch passes. Both dispatch exports end here.
fn queue_dispatch(handle: u64, kernel_index: i32, size: ComputeDispatchSize) -> StatusCode {
    let Ok(kernel_index) = usize::try_from(kernel_index) else {
        set_last_error("negative kernel index");
        return StatusCode::InvalidArgument;
    };

    match with_world_mut(|world| {
        let h: Handle<ComputeShaderEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
        let checked = world
            .resource::<ComputeShaderRegistry>()
            .check_kernel(h, kernel_index)
            .and_then(|()| match size {
                ComputeDispatchSize::Indirect { buffer, offset } => {
                    check_indirect_arguments(&world.resource::<ComputeBufferRegistry>(), buffer, offset)
                }
                ComputeDispatchSize::Groups(_) => Ok(()),
            });
        if let Err(error) = checked {
            set_last_error(&error.to_string());
            return StatusCode::InvalidArgument;
        }

        world.resource_mut::<ComputeDispatchQueue>().push(PendingDispatch {
            shader_handle: h,
            kernel_index,
            size,
        });
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Queue a compute shader dispatch (executed later by the render system).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_dispatch(handle: u64, kernel_index: i32, x: i32, y: i32, z: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let counts = [x, y, z].map(|count| u32::try_from(count).unwrap_or(0));
        match ComputeDispatchSize::groups(counts) {
            Ok(size) => queue_dispatch(handle, kernel_index, size),
            Err(error) => {
                set_last_error(&error.to_string());
                StatusCode::InvalidArgument
            }
        }
    })
}

/// Queue a compute shader dispatch whose workgroup counts the GPU reads when
/// it runs: three `u32`s at `args_offset` bytes into the `IndirectArguments`
/// compute buffer `args_buffer`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_dispatch_indirect(
    handle: u64,
    kernel_index: i32,
    args_buffer: u64,
    args_offset: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let buffer: Handle<ComputeBufferEntry> = Handle::from_bits(args_buffer).unwrap_or(Handle::PLACEHOLDER);
        queue_dispatch(
            handle,
            kernel_index,
            ComputeDispatchSize::Indirect {
                buffer,
                offset: u64::from(args_offset),
            },
        )
    })
}

/// Destroy a compute shader at the next `ComputeRelease`, keeping it alive for
/// any dispatch queued earlier in the same frame. When called on a thread with
/// no bound world (such as the CLR finalizer thread), queues the handle on its
/// owning registry's `DroppedHandles`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_destroy(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        match with_world(|world| {
            let Some(registry) = world.get_resource::<ComputeShaderRegistry>() else {
                set_last_error("compute shader registry missing");
                return StatusCode::InvalidArgument;
            };
            let h: Handle<ComputeShaderEntry> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            if registry.get(h).is_some() {
                registry.dropped_handles().push(h);
                StatusCode::Ok
            } else {
                set_last_error("invalid compute shader handle");
                StatusCode::InvalidArgument
            }
        }) {
            Some(status) => status,
            None => match Handle::from_bits(handle)
                .map(ComputeShaderRegistry::queue_finalized)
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
