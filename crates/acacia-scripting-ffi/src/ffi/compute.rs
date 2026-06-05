use acacia_ecs::World;
use acacia_gpu::compute_buffer::{ComputeBufferEntry, ComputeBufferRegistry, ComputeBufferType};
use acacia_gpu::compute_shader::{
    ComputeDispatchQueue, ComputeShaderEntry, ComputeShaderRegistry, PendingDispatch,
};
use acacia_gpu::handle::Handle;
use acacia_gpu::readback::{ReadbackRegistry, ReadbackRequest};
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, PipelineCache, ShaderModuleStore};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;
use acacia_shader::{preprocess, InMemorySourceProvider};
use std::panic::{catch_unwind, AssertUnwindSafe};

// ---------------------------------------------------------------------------
// ComputeShader FFI
// ---------------------------------------------------------------------------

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

fn sync_compute_buffer_to_cpu_in_world(
    world: &mut World,
    handle: Handle<ComputeBufferEntry>,
) -> Result<(), String> {
    let gpu_resources = RemovedComputeBufferGpuResources::take(world, true);
    if let (Some(gpu), Some(buffer_store)) = (
        gpu_resources.gpu.as_ref(),
        gpu_resources.buffer_store.as_ref(),
    ) {
        world
            .resource_mut::<ComputeBufferRegistry>()
            .sync_gpu_to_cpu(handle, gpu, buffer_store)
            .map(|_| ())
    } else {
        Ok(())
    }
}

struct RemovedComputeBufferGpuResources {
    world: *mut World,
    gpu: Option<GpuDevice>,
    buffer_store: Option<BufferStore>,
}

impl RemovedComputeBufferGpuResources {
    fn take(world: &mut World, include_gpu: bool) -> Self {
        let gpu = if include_gpu {
            world.remove_resource::<GpuDevice>()
        } else {
            None
        };
        let buffer_store = world.remove_resource::<BufferStore>();
        Self {
            world,
            gpu,
            buffer_store,
        }
    }
}

impl Drop for RemovedComputeBufferGpuResources {
    fn drop(&mut self) {
        // SAFETY: created from the unique `&mut World` supplied by the FFI
        // world callback and dropped before that callback returns.
        let world = unsafe { &mut *self.world };
        if let Some(gpu) = self.gpu.take() {
            world.insert_resource(gpu);
        }
        if let Some(buffer_store) = self.buffer_store.take() {
            world.insert_resource(buffer_store);
        }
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

/// Set a scalar float parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to at least `name_len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_compute_shader_set_float(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    value: f32,
) -> StatusCode {
    if name_ptr.is_null() {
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
            set_last_error("invalid UTF-8 in parameter name");
            return StatusCode::InvalidArgument;
        }
    };
    if !value.is_finite() {
        set_last_error("float parameter value must be finite");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let reg = world.resource_mut::<ComputeShaderRegistry>();
        let h: Handle<ComputeShaderEntry> = unsafe { Handle::from_bits(handle) };
        if reg.set_float(h, name, value) {
            StatusCode::Ok
        } else {
            set_last_error("invalid handle or parameter not found");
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

/// Set a scalar int parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to at least `name_len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_compute_shader_set_int(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    value: i32,
) -> StatusCode {
    if name_ptr.is_null() {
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
            set_last_error("invalid UTF-8 in parameter name");
            return StatusCode::InvalidArgument;
        }
    };
    match with_world_mut(|world| {
        let reg = world.resource_mut::<ComputeShaderRegistry>();
        let h: Handle<ComputeShaderEntry> = unsafe { Handle::from_bits(handle) };
        if reg.set_int(h, name, value) {
            StatusCode::Ok
        } else {
            set_last_error("invalid handle or parameter not found");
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

/// Set a vec4 parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to at least `name_len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_compute_shader_set_vector(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
) -> StatusCode {
    if name_ptr.is_null() {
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
            set_last_error("invalid UTF-8 in parameter name");
            return StatusCode::InvalidArgument;
        }
    };
    if !x.is_finite() || !y.is_finite() || !z.is_finite() || !w.is_finite() {
        set_last_error("vector parameter value must be finite");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let reg = world.resource_mut::<ComputeShaderRegistry>();
        let h: Handle<ComputeShaderEntry> = unsafe { Handle::from_bits(handle) };
        if reg.set_vector(h, name, [x, y, z, w]) {
            StatusCode::Ok
        } else {
            set_last_error("invalid handle or parameter not found");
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

/// Bind a compute buffer to a shader by name (recorded for later GPU dispatch).
///
/// # Safety
///
/// `name_ptr` must point to at least `name_len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_compute_shader_set_buffer(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    buffer_handle: u64,
) -> StatusCode {
    if name_ptr.is_null() {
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
            set_last_error("invalid UTF-8 in binding name");
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        let reg = world.resource_mut::<ComputeShaderRegistry>();
        let h: Handle<ComputeShaderEntry> = unsafe { Handle::from_bits(handle) };
        if reg.set_buffer_binding(h, name, buffer_handle) {
            StatusCode::Ok
        } else {
            set_last_error("invalid shader handle");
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

/// Bind a texture to a shader by name (recorded for later GPU dispatch).
///
/// # Safety
///
/// `name_ptr` must point to at least `name_len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_compute_shader_set_texture(
    handle: u64,
    name_ptr: *const u8,
    name_len: i32,
    texture_handle: u64,
) -> StatusCode {
    if name_ptr.is_null() {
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
            set_last_error("invalid UTF-8 in binding name");
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        let reg = world.resource_mut::<ComputeShaderRegistry>();
        let h: Handle<ComputeShaderEntry> = unsafe { Handle::from_bits(handle) };
        if reg.set_texture_binding(h, name, texture_handle) {
            StatusCode::Ok
        } else {
            set_last_error("invalid shader handle or unsupported texture binding");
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

// ---------------------------------------------------------------------------
// ComputeBuffer FFI
// ---------------------------------------------------------------------------

/// Create a new compute buffer.
///
/// # Safety
///
/// `out_handle` must be a valid, writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_compute_buffer_create(
    count: i32,
    stride: i32,
    buffer_type: i32,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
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
                unsafe { *out_handle = handle.to_bits() };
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
}

/// Set the data of a compute buffer.
///
/// # Safety
///
/// `data_ptr` must point to at least `data_len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_compute_buffer_set_data(
    handle: u64,
    data_ptr: *const u8,
    data_len: i32,
) -> StatusCode {
    if data_ptr.is_null() || data_len < 0 {
        set_last_error("null data pointer or negative length");
        return StatusCode::InvalidArgument;
    }
    let slice = unsafe { std::slice::from_raw_parts(data_ptr, data_len as usize) };

    match with_world_mut(|world| {
        let reg = world.resource_mut::<ComputeBufferRegistry>();
        let h: Handle<ComputeBufferEntry> = unsafe { Handle::from_bits(handle) };
        if reg.set_data(h, slice) {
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
}

/// Get the data of a compute buffer.
///
/// # Safety
///
/// `out_ptr` must point to at least `buf_len` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_compute_buffer_get_data(
    handle: u64,
    out_ptr: *mut u8,
    buf_len: i32,
) -> StatusCode {
    if out_ptr.is_null() || buf_len < 0 {
        set_last_error("null output pointer or negative length");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let h: Handle<ComputeBufferEntry> = unsafe { Handle::from_bits(handle) };
        if let Err(err) = sync_compute_buffer_to_cpu_in_world(world, h) {
            set_last_error(&format!("failed to synchronize compute buffer: {err}"));
            return StatusCode::InternalError;
        }
        let reg = world.resource::<ComputeBufferRegistry>();
        match reg.get_data(h) {
            Some(data) => {
                let copy_len = data.len().min(buf_len as usize);
                unsafe {
                    std::ptr::copy_nonoverlapping(data.as_ptr(), out_ptr, copy_len);
                }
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
}

/// Get the element count of a compute buffer.
///
/// # Safety
///
/// `out_count` must be a valid, writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_compute_buffer_get_count(
    handle: u64,
    out_count: *mut i32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let reg = world.resource::<ComputeBufferRegistry>();
        let h: Handle<ComputeBufferEntry> = unsafe { Handle::from_bits(handle) };
        match reg.get(h) {
            Some(entry) => {
                unsafe { *out_count = entry.count as i32 };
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
}

/// Get the stride of a compute buffer.
///
/// # Safety
///
/// `out_stride` must be a valid, writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_compute_buffer_get_stride(
    handle: u64,
    out_stride: *mut i32,
) -> StatusCode {
    if out_stride.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let reg = world.resource::<ComputeBufferRegistry>();
        let h: Handle<ComputeBufferEntry> = unsafe { Handle::from_bits(handle) };
        match reg.get(h) {
            Some(entry) => {
                unsafe { *out_stride = entry.stride as i32 };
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
}

/// Destroy a compute buffer.
#[no_mangle]
pub extern "C" fn acacia_compute_buffer_destroy(handle: u64) -> StatusCode {
    match with_world_mut(|world| {
        let h: Handle<ComputeBufferEntry> = unsafe { Handle::from_bits(handle) };
        let mut gpu_resources = RemovedComputeBufferGpuResources::take(world, false);
        let destroyed = {
            let reg = world.resource_mut::<ComputeBufferRegistry>();
            if let Some(buffer_store) = gpu_resources.buffer_store.as_mut() {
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
}

// ---------------------------------------------------------------------------
// AsyncGPUReadback FFI
// ---------------------------------------------------------------------------

/// Request a readback from a compute buffer.
///
/// # Safety
///
/// `out_handle` must be a valid, writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_readback_request_buffer(
    buffer_handle: u64,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let buf_h: Handle<ComputeBufferEntry> = unsafe { Handle::from_bits(buffer_handle) };
        if world
            .resource::<ComputeBufferRegistry>()
            .get(buf_h)
            .is_none()
        {
            set_last_error("invalid compute buffer handle");
            return StatusCode::InvalidArgument;
        }
        let mut gpu_resources = RemovedComputeBufferGpuResources::take(world, true);
        let (Some(gpu), Some(buffer_store)) = (
            gpu_resources.gpu.as_ref(),
            gpu_resources.buffer_store.as_mut(),
        ) else {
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
        unsafe { *out_handle = handle.to_bits() };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Poll the status of a readback request.
///
/// # Safety
///
/// `out_status` must be a valid, writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_readback_poll(handle: u64, out_status: *mut u8) -> StatusCode {
    if out_status.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let gpu_resources = RemovedComputeBufferGpuResources::take(world, true);
        let reg = world.resource_mut::<ReadbackRegistry>();
        let h: Handle<ReadbackRequest> = unsafe { Handle::from_bits(handle) };
        match reg.poll(h, gpu_resources.gpu.as_ref()) {
            Some(status) => {
                unsafe { *out_status = status as u8 };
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
}

/// Get the data from a completed readback request.
///
/// # Safety
///
/// `out_ptr` must point to at least `buf_len` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_readback_get_data(
    handle: u64,
    out_ptr: *mut u8,
    buf_len: i32,
) -> StatusCode {
    if out_ptr.is_null() || buf_len < 0 {
        set_last_error("null output pointer or negative length");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let reg = world.resource::<ReadbackRegistry>();
        let h: Handle<ReadbackRequest> = unsafe { Handle::from_bits(handle) };
        match reg.get_data(h) {
            Some(data) => {
                let copy_len = data.len().min(buf_len as usize);
                unsafe {
                    std::ptr::copy_nonoverlapping(data.as_ptr(), out_ptr, copy_len);
                }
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
}

/// Release a readback request, freeing its data.
#[no_mangle]
pub extern "C" fn acacia_readback_release(handle: u64) -> StatusCode {
    match with_world_mut(|world| {
        let reg = world.resource_mut::<ReadbackRegistry>();
        let h: Handle<ReadbackRequest> = unsafe { Handle::from_bits(handle) };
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
}

#[cfg(test)]
mod tests {
    use acacia_ecs::World;
    use acacia_gpu::ReadbackStatus;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use std::sync::{Mutex, MutexGuard};

    use super::*;

    static WORLD_PTR_LOCK: Mutex<()> = Mutex::new(());

    struct WorldPtrTestGuard {
        _lock: MutexGuard<'static, ()>,
    }

    impl WorldPtrTestGuard {
        fn new(world: &mut World) -> Self {
            let lock = WORLD_PTR_LOCK.lock().unwrap();
            set_world_ptr(world as *mut World);
            Self { _lock: lock }
        }
    }

    impl Drop for WorldPtrTestGuard {
        fn drop(&mut self) {
            clear_world_ptr();
        }
    }

    fn setup_world() -> World {
        let mut world = World::new();
        world.insert_resource(ComputeShaderRegistry::new());
        world.insert_resource(ComputeBufferRegistry::new());
        world.insert_resource(ReadbackRegistry::new());
        world
    }

    #[test]
    fn compute_shader_load_preprocesses_source() {
        let mut world = setup_world();
        let _guard = WorldPtrTestGuard::new(&mut world);
        let source = b"
            @compute @workgroup_size(8, 2)
            fn main() {}
        ";
        let mut handle = 0_u64;

        let status = unsafe {
            acacia_compute_shader_load(source.as_ptr(), source.len() as i32, &mut handle)
        };

        assert_eq!(status, StatusCode::Ok);
        let registry = world.resource::<ComputeShaderRegistry>();
        let entry = registry
            .get(unsafe { Handle::from_bits(handle) })
            .expect("shader should be loaded");
        assert_eq!(entry.kernels[0].name, "main");
        assert_eq!(entry.kernels[0].workgroup_size, [8, 2, 1]);
        assert!(entry.module.is_none());
    }

    #[test]
    fn compute_shader_load_rejects_missing_import() {
        let mut world = setup_world();
        let _guard = WorldPtrTestGuard::new(&mut world);
        let source = br#"
            #import "missing.wgsl"
            @compute @workgroup_size(1)
            fn main() {}
        "#;
        let mut handle = 0_u64;

        let status = unsafe {
            acacia_compute_shader_load(source.as_ptr(), source.len() as i32, &mut handle)
        };

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(handle, 0);
    }

    #[test]
    fn compute_shader_load_missing_registry_returns_error() {
        let mut world = World::new();
        let _guard = WorldPtrTestGuard::new(&mut world);
        let source = b"@compute @workgroup_size(1)\nfn main() {}";
        let mut handle = 0_u64;

        let status = unsafe {
            acacia_compute_shader_load(source.as_ptr(), source.len() as i32, &mut handle)
        };

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(handle, 0);
    }

    #[test]
    fn compute_shader_uniform_setters_reject_non_finite_values() {
        let name = b"value";

        let status = unsafe {
            acacia_compute_shader_set_float(123, name.as_ptr(), name.len() as i32, f32::NAN)
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = unsafe {
            acacia_compute_shader_set_vector(
                123,
                name.as_ptr(),
                name.len() as i32,
                0.0,
                f32::INFINITY,
                0.0,
                1.0,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn readback_ffi_requires_gpu_resources() {
        let mut world = setup_world();
        let _guard = WorldPtrTestGuard::new(&mut world);
        let mut buffer_handle = 0_u64;
        let status =
            unsafe { acacia_compute_buffer_create(4, 1, 2, &mut buffer_handle as *mut u64) };
        assert_eq!(status, StatusCode::Ok);

        let source = [9_u8, 8, 7, 6];
        let status = unsafe {
            acacia_compute_buffer_set_data(buffer_handle, source.as_ptr(), source.len() as i32)
        };
        assert_eq!(status, StatusCode::Ok);

        let mut readback_handle = 0_u64;
        let status = unsafe {
            acacia_readback_request_buffer(buffer_handle, &mut readback_handle as *mut u64)
        };
        assert_eq!(status, StatusCode::InternalError);
        assert_eq!(readback_handle, 0);
    }

    #[test]
    fn readback_ffi_rejects_invalid_arguments() {
        let mut world = setup_world();
        let _guard = WorldPtrTestGuard::new(&mut world);
        let mut readback_status = 0_u8;
        let mut output = [0_u8; 4];

        let status = unsafe { acacia_readback_request_buffer(123, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let mut readback_handle = 0_u64;
        let status =
            unsafe { acacia_readback_request_buffer(123, &mut readback_handle as *mut u64) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = unsafe { acacia_readback_poll(123, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = unsafe { acacia_readback_poll(123, &mut readback_status as *mut u8) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = unsafe { acacia_readback_get_data(123, std::ptr::null_mut(), 4) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = unsafe { acacia_readback_get_data(123, output.as_mut_ptr(), -1) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = unsafe { acacia_readback_get_data(123, output.as_mut_ptr(), 4) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_readback_release(123), StatusCode::InvalidArgument);
    }

    #[test]
    fn readback_ffi_gpu_path_roundtrips_unaligned_buffer() {
        let gpu = match GpuDevice::new(None) {
            Ok(gpu) => gpu,
            Err(_) => {
                eprintln!("skipping GPU FFI readback test: no adapter available");
                return;
            }
        };
        let mut world = setup_world();
        world.insert_resource(gpu);
        world.insert_resource(BufferStore::new());

        {
            let _guard = WorldPtrTestGuard::new(&mut world);
            let mut buffer_handle = 0_u64;
            let status =
                unsafe { acacia_compute_buffer_create(3, 1, 2, &mut buffer_handle as *mut u64) };
            assert_eq!(status, StatusCode::Ok);

            let source = [4_u8, 5, 6];
            let status = unsafe {
                acacia_compute_buffer_set_data(buffer_handle, source.as_ptr(), source.len() as i32)
            };
            assert_eq!(status, StatusCode::Ok);

            let mut readback_handle = 0_u64;
            let status = unsafe {
                acacia_readback_request_buffer(buffer_handle, &mut readback_handle as *mut u64)
            };
            assert_eq!(status, StatusCode::Ok);
            assert!(world.get_resource::<GpuDevice>().is_some());
            assert!(world.get_resource::<BufferStore>().is_some());

            let mut readback_status = ReadbackStatus::Pending as u8;
            for _ in 0..64 {
                world.resource::<GpuDevice>().poll_wait();
                let status = unsafe { acacia_readback_poll(readback_handle, &mut readback_status) };
                assert_eq!(status, StatusCode::Ok);
                assert!(world.get_resource::<GpuDevice>().is_some());
                assert!(world.get_resource::<BufferStore>().is_some());
                if readback_status != ReadbackStatus::Pending as u8 {
                    break;
                }
                std::thread::yield_now();
            }
            assert_eq!(readback_status, ReadbackStatus::Done as u8);

            let mut output = [0_u8; 3];
            let status = unsafe {
                acacia_readback_get_data(readback_handle, output.as_mut_ptr(), output.len() as i32)
            };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(output, source);
            assert_eq!(acacia_readback_release(readback_handle), StatusCode::Ok);
        }

        let _ = world.remove_resource::<BufferStore>();
        if let Some(gpu) = world.remove_resource::<GpuDevice>() {
            gpu.poll_and_destroy();
        }
    }
}
