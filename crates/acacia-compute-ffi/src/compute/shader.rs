use acacia_ecs::World;
use acacia_gpu::compute_shader::{
    ComputeDispatchQueue, ComputeShaderEntry, ComputeShaderRegistry, PendingDispatch,
};
use acacia_gpu::handle::Handle;
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, PipelineCache, ShaderModuleStore};
use acacia_scripting_core::abi::{ArgError, Out, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{StatusCode, report};
use acacia_shader::{Shader, ShaderVariantCache};

use acacia_scripting_core::assets::loaded_asset;

struct RemovedComputeGpuResources<'w> {
    world: &'w mut World,
    gpu: Option<GpuDevice>,
    shader_modules: Option<ShaderModuleStore>,
    bind_groups: Option<BindGroupStore>,
    buffer_store: Option<BufferStore>,
    pipelines: Option<PipelineCache>,
}

impl<'w> RemovedComputeGpuResources<'w> {
    fn take(world: &'w mut World, include_pipeline_cache: bool) -> Self {
        let gpu = world.remove_resource::<GpuDevice>();
        let shader_modules = world.remove_resource::<ShaderModuleStore>();
        let bind_groups = if include_pipeline_cache {
            world.remove_resource::<BindGroupStore>()
        } else {
            None
        };
        let buffer_store = if include_pipeline_cache {
            world.remove_resource::<BufferStore>()
        } else {
            None
        };
        let pipelines = if include_pipeline_cache {
            world.remove_resource::<PipelineCache>()
        } else {
            None
        };
        Self {
            world,
            gpu,
            shader_modules,
            bind_groups,
            buffer_store,
            pipelines,
        }
    }
}

impl Drop for RemovedComputeGpuResources<'_> {
    fn drop(&mut self) {
        let world = &mut *self.world;
        if let Some(gpu) = self.gpu.take() {
            world.insert_resource(gpu);
        }
        if let Some(shader_modules) = self.shader_modules.take() {
            world.insert_resource(shader_modules);
        }
        if let Some(bind_groups) = self.bind_groups.take() {
            world.insert_resource(bind_groups);
        }
        if let Some(buffer_store) = self.buffer_store.take() {
            world.insert_resource(buffer_store);
        }
        if let Some(pipelines) = self.pipelines.take() {
            world.insert_resource(pipelines);
        }
    }
}

/// Instantiate a mutable compute-shader binding state from a loaded baked shader asset.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_instantiate(
    asset_handle: u64,
    out_handle: Out<'_, u64>,
) -> StatusCode {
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
            match asset.compute_package(cache.library()) {
                Ok(package) => package,
                Err(error) => {
                    set_last_error(&error);
                    return StatusCode::InvalidArgument;
                }
            }
        };
        if world.get_resource::<ComputeShaderRegistry>().is_none() {
            set_last_error("compute shader registry missing");
            return StatusCode::InternalError;
        }

        let mut gpu_resources = RemovedComputeGpuResources::take(world, false);
        let world = &mut *gpu_resources.world;
        let Some(gpu) = gpu_resources.gpu.as_ref() else {
            set_last_error("GPU device missing");
            return StatusCode::InternalError;
        };
        let Some(shader_modules) = gpu_resources.shader_modules.as_mut() else {
            set_last_error("shader module store missing");
            return StatusCode::InternalError;
        };
        let registry = world.resource_mut::<ComputeShaderRegistry>();
        match registry.load_package(package, gpu, shader_modules) {
            Ok(handle) => {
                out_handle.write(handle.to_bits());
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
}

fn destroy_compute_shader_in_world(world: &mut World, handle: u64) -> Result<(), String> {
    if world.get_resource::<ComputeShaderRegistry>().is_none() {
        return Err("compute shader registry missing".to_string());
    }

    let shader_handle: Handle<ComputeShaderEntry> = Handle::from_bits(handle);
    let mut gpu_resources = RemovedComputeGpuResources::take(world, true);
    let world = &mut *gpu_resources.world;
    let destroyed = {
        let registry = world
            .get_resource_mut::<ComputeShaderRegistry>()
            .ok_or_else(|| "compute shader registry missing".to_string())?;
        if let Some(shader_modules) = gpu_resources.shader_modules.as_mut() {
            registry.destroy_with_gpu_resources(
                shader_handle,
                shader_modules,
                gpu_resources.bind_groups.as_mut(),
                gpu_resources.buffer_store.as_mut(),
                gpu_resources.pipelines.as_mut(),
            )
        } else {
            registry.destroy(shader_handle)
        }
    };

    if destroyed {
        Ok(())
    } else {
        Err("invalid compute shader handle".to_string())
    }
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
        let h: Handle<ComputeShaderEntry> = Handle::from_bits(handle);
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
}

/// Queue a compute shader dispatch (executed later by the render system).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_dispatch(
    handle: u64,
    kernel_index: i32,
    x: i32,
    y: i32,
    z: i32,
) -> StatusCode {
    if kernel_index < 0 {
        set_last_error("negative kernel index");
        return StatusCode::InvalidArgument;
    }
    if x <= 0 || y <= 0 || z <= 0 {
        set_last_error("dispatch group counts must be positive");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let h: Handle<ComputeShaderEntry> = Handle::from_bits(handle);
        let kernel_count = world.resource::<ComputeShaderRegistry>().kernel_count(h);
        if kernel_count == 0 {
            set_last_error("invalid shader handle");
            return StatusCode::InvalidArgument;
        }
        if (kernel_index as usize) >= kernel_count {
            set_last_error("kernel index out of range");
            return StatusCode::InvalidArgument;
        }

        world
            .resource_mut::<ComputeDispatchQueue>()
            .push(PendingDispatch {
                shader_handle: h,
                kernel_index: kernel_index as usize,
                groups: [x as u32, y as u32, z as u32],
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

/// Destroy a compute shader.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_destroy(handle: u64) -> StatusCode {
    match with_world_mut(
        |world| match destroy_compute_shader_in_world(world, handle) {
            Ok(()) => StatusCode::Ok,
            Err(err) => {
                set_last_error(&err);
                StatusCode::InvalidArgument
            }
        },
    ) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
