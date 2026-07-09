use acacia_ecs::World;
use acacia_gpu::compute_shader::{
    ComputeDispatchQueue, ComputeShaderEntry, ComputeShaderRegistry, PendingDispatch,
};
use acacia_gpu::handle::Handle;
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, PipelineCache, ShaderModuleStore};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;
use acacia_shader::{preprocess, InMemorySourceProvider};
use std::panic::{catch_unwind, AssertUnwindSafe};

const INLINE_COMPUTE_SHADER_PATH: &str = "__acacia_compute_inline.wgsl";

fn preprocess_compute_source(source: &str) -> Result<String, String> {
    let mut provider = InMemorySourceProvider::new();
    provider.insert(INLINE_COMPUTE_SHADER_PATH, source);
    let defines = std::collections::BTreeSet::new();
    preprocess(INLINE_COMPUTE_SHADER_PATH, source, &defines, &provider)
        .map(|output| output.wgsl)
        .map_err(|err| err.to_string())
}

struct RemovedComputeGpuResources {
    world: *mut World,
    gpu: Option<GpuDevice>,
    shader_modules: Option<ShaderModuleStore>,
    bind_groups: Option<BindGroupStore>,
    buffer_store: Option<BufferStore>,
    pipelines: Option<PipelineCache>,
}

impl RemovedComputeGpuResources {
    fn take(world: &mut World, include_pipeline_cache: bool) -> Self {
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

    fn has_shader_module_path(&self) -> bool {
        self.gpu.is_some() && self.shader_modules.is_some()
    }
}

impl Drop for RemovedComputeGpuResources {
    fn drop(&mut self) {
        // SAFETY: created from the unique `&mut World` supplied by the FFI
        // world callback and dropped before that callback returns.
        let world = unsafe { &mut *self.world };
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

fn load_compute_shader_in_world(world: &mut World, source: String) -> Result<u64, String> {
    if world.get_resource::<ComputeShaderRegistry>().is_none() {
        return Err("compute shader registry missing".to_string());
    }

    let mut gpu_resources = RemovedComputeGpuResources::take(world, false);
    let result = catch_unwind(AssertUnwindSafe(|| {
        let registry = world
            .get_resource_mut::<ComputeShaderRegistry>()
            .ok_or_else(|| "compute shader registry missing".to_string())?;
        if gpu_resources.has_shader_module_path() {
            let gpu = gpu_resources.gpu.as_ref().expect("checked above");
            let shader_modules = gpu_resources
                .shader_modules
                .as_mut()
                .expect("checked above");
            registry
                .load_with_module(source, gpu, shader_modules)
                .map_err(|err| err.to_string())
        } else {
            registry
                .load_preprocessed(source)
                .map_err(|err| err.to_string())
        }
    }));

    match result {
        Ok(Ok(handle)) => Ok(handle.to_bits()),
        Ok(Err(err)) => Err(err),
        Err(_) => Err("compute shader load panicked".to_string()),
    }
}

fn destroy_compute_shader_in_world(world: &mut World, handle: u64) -> Result<(), String> {
    if world.get_resource::<ComputeShaderRegistry>().is_none() {
        return Err("compute shader registry missing".to_string());
    }

    let shader_handle: Handle<ComputeShaderEntry> = unsafe { Handle::from_bits(handle) };
    let mut gpu_resources = RemovedComputeGpuResources::take(world, true);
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

/// Load a compute shader from WGSL source string.
///
/// # Safety
///
/// `source_ptr` must point to at least `source_len` readable bytes.
/// `out_handle` must be a valid, writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_compute_shader_load(
    source_ptr: *const u8,
    source_len: i32,
    out_handle: *mut u64,
) -> StatusCode {
    if source_ptr.is_null() || out_handle.is_null() {
        set_last_error("null pointer argument");
        return StatusCode::InvalidArgument;
    }
    if source_len < 0 {
        set_last_error("negative source length");
        return StatusCode::InvalidArgument;
    }
    let source = unsafe { std::slice::from_raw_parts(source_ptr, source_len as usize) };
    let source = match std::str::from_utf8(source) {
        Ok(s) => s.to_string(),
        Err(_) => {
            set_last_error("invalid UTF-8 in shader source");
            return StatusCode::InvalidArgument;
        }
    };
    let source = match preprocess_compute_source(&source) {
        Ok(source) => source,
        Err(err) => {
            set_last_error(&format!("failed to preprocess compute shader: {err}"));
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| match load_compute_shader_in_world(world, source) {
        Ok(handle) => {
            unsafe { *out_handle = handle };
            StatusCode::Ok
        }
        Err(err) => {
            set_last_error(&format!("failed to load compute shader: {err}"));
            StatusCode::InvalidArgument
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Find a kernel index by entry point name.
///
/// # Safety
///
/// `name_ptr` must point to at least `name_len` readable bytes.
/// `out_index` must be a valid, writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_compute_shader_find_kernel(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    out_index: *mut i32,
) -> StatusCode {
    if name_ptr.is_null() || out_index.is_null() {
        set_last_error("null pointer argument");
        return StatusCode::InvalidArgument;
    }
    if name_len < 0 {
        set_last_error("negative name length");
        return StatusCode::InvalidArgument;
    }
    let name = unsafe { std::slice::from_raw_parts(name_ptr, name_len as usize) };
    let name = match std::str::from_utf8(name) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("invalid UTF-8 in kernel name");
            return StatusCode::InvalidArgument;
        }
    };

    match with_world(|world| {
        let reg = world.resource::<ComputeShaderRegistry>();
        let h: Handle<ComputeShaderEntry> = unsafe { Handle::from_bits(handle) };
        match reg.find_kernel(h, name) {
            Some(idx) => {
                unsafe { *out_index = idx as i32 };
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
#[no_mangle]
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
        let h: Handle<ComputeShaderEntry> = unsafe { Handle::from_bits(handle) };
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
#[no_mangle]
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
