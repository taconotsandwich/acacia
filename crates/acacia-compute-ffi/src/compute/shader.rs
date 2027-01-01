use acacia_ffi_abi::{ArgError, Out, utf8};
use acacia_gpu::FinalizeOutcome;
use acacia_gpu::compute_buffer::{ComputeBufferEntry, ComputeBufferRegistry};
use acacia_gpu::compute_shader::dispatch::{
    ComputeDispatchQueue, ComputeDispatchSize, PendingDispatch, check_indirect_arguments,
};
use acacia_gpu::compute_shader::{ComputeQueueError, ComputeShaderHandle, ComputeShaderRegistry};
use acacia_gpu::engine::{compute_input_to_parts, compute_kernel_from_parts, compute_kernel_to_parts};
use acacia_rendering_ffi::gpu_resources::{GpuResourcesMask, RemovedGpuResources};
use acacia_rhi::Handle;
use acacia_scripting_core::assets::typed_asset_handle;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{StatusCode, report};
use acacia_shader::engine::shader_compute_package;
use acacia_shader::{Shader, ShaderVariantCache};

use super::errors::{ShaderCallError, in_world, shader_call};

pub(super) fn shader_handle(bits: u64) -> ComputeShaderHandle {
    Handle::from_bits(bits).unwrap_or(Handle::PLACEHOLDER)
}

/// Instantiate a mutable compute-shader binding state from a loaded baked shader asset.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_instantiate(asset_handle: u64, out_handle: Out<'_, u64>) -> StatusCode {
    shader_call(|| {
        if out_handle.is_null() {
            return Ok(report("out_handle", ArgError::Null { len: None }));
        }
        let asset_handle = typed_asset_handle::<Shader>(asset_handle).ok_or(ShaderCallError::ShaderNotLoaded)?;
        let asset = asset_handle.get().ok_or(ShaderCallError::ShaderNotLoaded)?;

        in_world(with_world_mut(|world| {
            let package = {
                let cache = world
                    .get_resource::<ShaderVariantCache>()
                    .ok_or(ShaderCallError::MissingResource("ShaderVariantCache"))?;
                shader_compute_package(&asset, cache.library())?
            };
            if world.get_resource::<ComputeShaderRegistry>().is_none() {
                return Err(ShaderCallError::MissingResource("ComputeShaderRegistry"));
            }

            let mut gpu_resources =
                RemovedGpuResources::take(world, GpuResourcesMask::new().with_gpu(true).with_shader_modules(true));
            let world = &mut *gpu_resources.world;
            let gpu = gpu_resources
                .gpu
                .as_ref()
                .ok_or(ShaderCallError::MissingResource("GpuDevice"))?;
            let shader_modules = gpu_resources
                .shader_modules
                .as_mut()
                .ok_or(ShaderCallError::MissingResource("ShaderModuleStore"))?;
            let mut shaders = world.resource_mut::<ComputeShaderRegistry>();
            let handle = shaders
                .load_package(package, gpu, shader_modules)
                .map_err(|error| ShaderCallError::ModuleNotCreated(error.to_string()))?;
            shaders.set_source(handle, asset_handle.id());
            out_handle.write(handle.value());
            Ok(StatusCode::Ok)
        }))
    })
}

/// Write the slot `find` gives for the name to `out_slot`.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
unsafe fn named_slot(
    name_ptr: *const u8,
    name_len: i32,
    out_slot: Out<'_, u32>,
    find: impl FnOnce(&ComputeShaderRegistry, &str) -> Result<u32, ShaderCallError>,
) -> StatusCode {
    shader_call(|| {
        // SAFETY: the caller passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return Ok(report("name_ptr", err)),
        };
        if out_slot.is_null() {
            return Ok(report("out_slot", ArgError::Null { len: None }));
        }
        in_world(with_world(|world| {
            let shaders = world
                .get_resource::<ComputeShaderRegistry>()
                .ok_or(ShaderCallError::MissingResource("ComputeShaderRegistry"))?;
            out_slot.write(find(&shaders, name)?);
            Ok(StatusCode::Ok)
        }))
    })
}

/// The slot in compute shader `handle` of its kernel of this name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_shader_kernel(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    out_slot: Out<'_, u32>,
) -> StatusCode {
    // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
    unsafe {
        named_slot(name_ptr, name_len, out_slot, |shaders, name| {
            Ok(compute_kernel_to_parts(shaders.kernel(shader_handle(handle), name)?).1)
        })
    }
}

/// The slot in compute shader `handle` of its input of this name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_compute_shader_input(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    out_slot: Out<'_, u32>,
) -> StatusCode {
    // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
    unsafe {
        named_slot(name_ptr, name_len, out_slot, |shaders, name| {
            Ok(compute_input_to_parts(shaders.input(shader_handle(handle), name)?).1)
        })
    }
}

/// Queue a dispatch of `size` of the kernel in `kernel_slot` of the shader
/// `kernel_shader` for compute shader `handle`, after the checks every
/// dispatch passes. Both dispatch exports end here.
fn queue_dispatch(
    handle: u64,
    kernel_shader: u64,
    kernel_slot: u32,
    size: Result<ComputeDispatchSize, ComputeQueueError>,
) -> StatusCode {
    shader_call(|| {
        let size = size?;
        in_world(with_world_mut(|world| {
            let shader = shader_handle(handle);
            let kernel = compute_kernel_from_parts(kernel_shader, kernel_slot);
            world
                .get_resource::<ComputeShaderRegistry>()
                .ok_or(ShaderCallError::MissingResource("ComputeShaderRegistry"))?
                .check_kernel(shader, kernel)?;
            if let ComputeDispatchSize::Indirect { buffer, offset } = size {
                let buffers = world
                    .get_resource::<ComputeBufferRegistry>()
                    .ok_or(ShaderCallError::MissingResource("ComputeBufferRegistry"))?;
                check_indirect_arguments(&buffers, buffer, offset)?;
            }
            world
                .get_resource_mut::<ComputeDispatchQueue>()
                .ok_or(ShaderCallError::MissingResource("ComputeDispatchQueue"))?
                .push(PendingDispatch {
                    shader_handle: shader,
                    kernel,
                    size,
                });
            Ok(StatusCode::Ok)
        }))
    })
}

/// Queue a compute shader dispatch (executed later by the render system).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_dispatch(
    handle: u64,
    kernel_shader: u64,
    kernel_slot: u32,
    x: i32,
    y: i32,
    z: i32,
) -> StatusCode {
    let counts = [x, y, z].map(|count| u32::try_from(count).unwrap_or(0));
    queue_dispatch(handle, kernel_shader, kernel_slot, ComputeDispatchSize::groups(counts))
}

/// Queue a compute shader dispatch whose workgroup counts the GPU reads when
/// it runs: three `u32`s at `args_offset` bytes into the compute buffer
/// `args_buffer`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_dispatch_indirect(
    handle: u64,
    kernel_shader: u64,
    kernel_slot: u32,
    args_buffer: u64,
    args_offset: u32,
) -> StatusCode {
    let buffer: Handle<ComputeBufferEntry> = Handle::from_bits(args_buffer).unwrap_or(Handle::PLACEHOLDER);
    queue_dispatch(
        handle,
        kernel_shader,
        kernel_slot,
        Ok(ComputeDispatchSize::Indirect {
            buffer,
            offset: u64::from(args_offset),
        }),
    )
}

/// Destroy a compute shader at the next `ComputeRelease`, keeping it alive for
/// any dispatch queued earlier in the same frame. When called on a thread with
/// no bound world (such as the CLR finalizer thread), queues the handle on its
/// owning registry's `DroppedHandles`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_destroy(handle: u64) -> StatusCode {
    shader_call(|| {
        let destroyed = with_world(|world| {
            let shaders = world
                .get_resource::<ComputeShaderRegistry>()
                .ok_or(ShaderCallError::MissingResource("ComputeShaderRegistry"))?;
            let shader = shader_handle(handle);
            if shaders.get(shader).is_none() {
                return Err(ComputeQueueError::InvalidShaderHandle.into());
            }
            shaders.dropped_handles().push(shader);
            Ok(StatusCode::Ok)
        });
        destroyed.unwrap_or_else(|| {
            match Handle::from_bits(handle)
                .map(ComputeShaderRegistry::queue_finalized)
                .unwrap_or(FinalizeOutcome::Unknown)
            {
                FinalizeOutcome::Queued | FinalizeOutcome::WorldDropped => Ok(StatusCode::Ok),
                FinalizeOutcome::Unknown => in_world(None),
            }
        })
    })
}
