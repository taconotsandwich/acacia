use acacia_ecs::Resource;

use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferUsages, Handle,
    ShaderStages, StorageTextureAccess, TextureFormat as RhiTextureFormat, TextureSampleClass, TextureSampleType,
    TextureViewDimension,
};

use crate::api::{CommandEncoderDescriptor, ComputePassDescriptor};
use crate::bind_group_store::{BindGroupStore, CachedBindGroupEntry};
use crate::buffer_store::BufferStore;
use crate::compute_buffer::{ComputeBufferEntry, ComputeBufferHandle, ComputeBufferRegistry, ComputeBufferType};
use crate::device::GpuDevice;
use crate::engine::{RenderTextureState, texture_format_to_rhi};
use crate::handle::{
    GpuBindGroupId, GpuBindGroupLayoutId, GpuBufferId, GpuComputePipelineId, GpuShaderModuleId, GpuTextureId,
};
use crate::pipeline_cache::{CachedComputePipelineDesc, PipelineCache};
use crate::render_texture::{RenderTextureEntry, RenderTextureRegistry};
use crate::runtime_texture::{RuntimeTextureEntry, RuntimeTextureRegistry};
use crate::shader_module_store::ShaderModuleStore;
use crate::{SamplerCache, TextureStore};

use super::{
    ComputeDispatchError, ComputeShaderEntry, ComputeShaderHandle, ComputeShaderRegistry, ComputeStorageTextureLayout,
};

/// A pending compute dispatch recorded by FFI, consumed by the render system.
#[derive(Debug, Clone)]
pub struct PendingDispatch {
    pub shader_handle: ComputeShaderHandle,
    pub kernel_index: usize,
    pub size: ComputeDispatchSize,
}

/// The workgroup counts a [`PendingDispatch`] runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComputeDispatchSize {
    /// Fixed counts along X, Y and Z.
    Groups([u32; 3]),
    /// Counts the GPU reads when the dispatch runs: three `u32`s at `offset`
    /// bytes into the `IndirectArguments` compute buffer `buffer`.
    Indirect { buffer: ComputeBufferHandle, offset: u64 },
}

impl ComputeDispatchSize {
    /// Fixed counts along X, Y and Z, each of which must be positive.
    pub fn groups(counts: [u32; 3]) -> Result<Self, ComputeDispatchError> {
        if counts.contains(&0) {
            return Err(ComputeDispatchError::EmptyGroupCount);
        }
        Ok(Self::Groups(counts))
    }
}

/// Bytes one indirect dispatch reads: the X, Y and Z workgroup counts.
pub const INDIRECT_DISPATCH_ARGS_SIZE: u64 = 12;

/// Checks that `offset` names the three workgroup counts of an indirect
/// dispatch inside the `IndirectArguments` buffer `buffer`.
///
/// Callers check this when they queue a dispatch, and the dispatch system
/// again when it runs one, since the buffer may change in between.
pub fn check_indirect_arguments(
    buffers: &ComputeBufferRegistry,
    buffer: ComputeBufferHandle,
    offset: u64,
) -> Result<(), ComputeDispatchError> {
    let entry = buffers.get(buffer).ok_or(ComputeDispatchError::InvalidIndirectBuffer)?;
    if entry.buffer_type != ComputeBufferType::IndirectArguments {
        return Err(ComputeDispatchError::IndirectBufferNotIndirectArguments);
    }
    if !offset.is_multiple_of(4) {
        return Err(ComputeDispatchError::MisalignedIndirectOffset { offset });
    }
    let size = entry.data.len() as u64;
    if offset
        .checked_add(INDIRECT_DISPATCH_ARGS_SIZE)
        .is_none_or(|end| end > size)
    {
        return Err(ComputeDispatchError::IndirectArgumentsOutOfRange { offset, size });
    }
    Ok(())
}

/// Queue of deferred compute dispatches recorded by FFI calls.
pub struct ComputeDispatchQueue {
    pub(super) pending: Vec<PendingDispatch>,
}

fn drain_vec_preserving_capacity<T>(source: &mut Vec<T>) -> Vec<T> {
    let mut drained = Vec::with_capacity(source.len());
    drained.append(source);
    drained
}

impl Resource for ComputeDispatchQueue {}

impl ComputeDispatchQueue {
    pub fn new() -> Self {
        Self { pending: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub fn push(&mut self, dispatch: PendingDispatch) {
        self.pending.push(dispatch);
    }

    pub fn drain(&mut self) -> Vec<PendingDispatch> {
        drain_vec_preserving_capacity(&mut self.pending)
    }
}

impl Default for ComputeDispatchQueue {
    fn default() -> Self {
        Self::new()
    }
}

pub struct ComputeDispatchContext<'a> {
    pub gpu: &'a GpuDevice,
    pub shader_modules: &'a ShaderModuleStore,
    pub bind_groups: &'a mut BindGroupStore,
    pub buffer_store: &'a mut BufferStore,
    pub texture_store: &'a mut TextureStore,
    pub runtime_textures: &'a mut RuntimeTextureRegistry,
    pub render_textures: &'a mut RenderTextureRegistry,
    pub sampler_cache: &'a SamplerCache,
    pub pipeline_cache: &'a mut PipelineCache,
}

pub fn execute_compute_dispatches(
    queue: &mut ComputeDispatchQueue,
    shaders: &mut ComputeShaderRegistry,
    compute_buffers: &mut ComputeBufferRegistry,
    context: &mut ComputeDispatchContext<'_>,
) -> Result<usize, ComputeDispatchError> {
    let pending = queue.drain();
    let mut executed = 0;

    for (index, dispatch) in pending.iter().enumerate() {
        if let Err(err) = execute_single_dispatch(dispatch, shaders, compute_buffers, context) {
            queue.pending.extend_from_slice(&pending[index + 1..]);
            return Err(err);
        }
        executed += 1;
    }

    Ok(executed)
}

pub(crate) fn execute_single_dispatch(
    dispatch: &PendingDispatch,
    shaders: &mut ComputeShaderRegistry,
    compute_buffers: &mut ComputeBufferRegistry,
    context: &mut ComputeDispatchContext<'_>,
) -> Result<(), ComputeDispatchError> {
    let plan = build_dispatch_plan(dispatch, shaders, compute_buffers, context)?;

    let layout_handle = if plan.has_bindings() {
        Some(match plan.bind_group_layout {
            Some(layout) => layout,
            None => {
                let layout = create_compute_bind_group_layout(context.bind_groups, context.gpu, &plan)?;
                let entry = shaders
                    .get_mut(dispatch.shader_handle)
                    .ok_or(ComputeDispatchError::InvalidShaderHandle)?;
                let kernel = entry
                    .kernels
                    .get_mut(dispatch.kernel_index)
                    .ok_or(ComputeDispatchError::InvalidKernelIndex)?;
                kernel.bind_group_layout = Some(layout);
                layout
            }
        })
    } else {
        None
    };

    let pipeline = match plan.pipeline {
        Some(pipeline) => pipeline,
        None => {
            let layout = if let Some(layout_handle) = layout_handle {
                vec![layout_handle]
            } else {
                Vec::new()
            };
            let desc = CachedComputePipelineDesc {
                label: "compute_dispatch",
                layout: &layout,
                shader: plan.module,
                entry_point: &plan.kernel_name,
            };
            let pipeline = context.pipeline_cache.get_or_create_compute(
                context.gpu,
                context.shader_modules,
                context.bind_groups,
                &desc,
            )?;
            let entry = shaders
                .get_mut(dispatch.shader_handle)
                .ok_or(ComputeDispatchError::InvalidShaderHandle)?;
            let kernel = entry
                .kernels
                .get_mut(dispatch.kernel_index)
                .ok_or(ComputeDispatchError::InvalidKernelIndex)?;
            kernel.pipeline = Some(pipeline);
            pipeline
        }
    };

    let size = match dispatch.size {
        ComputeDispatchSize::Groups(groups) => GpuDispatchSize::Groups(groups),
        ComputeDispatchSize::Indirect { buffer, offset } => {
            check_indirect_arguments(compute_buffers, buffer, offset)?;
            let buffer = compute_buffers
                .ensure_gpu_buffer(buffer, context.gpu, context.buffer_store)
                .ok_or(ComputeDispatchError::InvalidIndirectBuffer)?;
            GpuDispatchSize::Indirect { buffer, offset }
        }
    };

    let pipeline_ref = context.pipeline_cache.get_compute(pipeline)?;
    let bind_group = match layout_handle {
        Some(layout_handle) => Some(create_compute_bind_group(
            context.bind_groups,
            context.gpu,
            layout_handle,
            &plan,
            context.buffer_store,
            context.texture_store,
            context.sampler_cache,
        )?),
        None => None,
    };

    let result = (|| {
        let mut encoder = context.gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("compute_dispatch"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some("compute_dispatch"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline_ref);
            if let Some(bind_group) = bind_group {
                let bind_group_ref = context.bind_groups.get_group(bind_group)?;
                pass.set_bind_group(0, bind_group_ref, &[]);
            }
            match size {
                GpuDispatchSize::Groups(groups) => pass.dispatch_workgroups(groups[0], groups[1], groups[2]),
                GpuDispatchSize::Indirect { buffer, offset } => {
                    pass.dispatch_workgroups_indirect(context.buffer_store.get(buffer)?, offset);
                }
            }
        }
        context.gpu.submit(encoder.finish())?;
        Ok(())
    })();

    if let Some(bind_group) = bind_group {
        let _ = context.bind_groups.destroy_group(bind_group);
    }

    result
}

/// A dispatch's workgroup counts with its indirect arguments buffer on the GPU.
#[derive(Clone, Copy)]
enum GpuDispatchSize {
    Groups([u32; 3]),
    Indirect { buffer: GpuBufferId, offset: u64 },
}

struct DispatchPlan {
    module: GpuShaderModuleId,
    kernel_name: String,
    bind_group_layout: Option<GpuBindGroupLayoutId>,
    pipeline: Option<GpuComputePipelineId>,
    storage_buffers: Vec<ResolvedStorageBuffer>,
    uniform_buffers: Vec<ResolvedUniformBuffer>,
    textures: Vec<ResolvedTexture>,
    storage_textures: Vec<ResolvedStorageTexture>,
}

impl DispatchPlan {
    fn has_bindings(&self) -> bool {
        !self.storage_buffers.is_empty()
            || !self.uniform_buffers.is_empty()
            || !self.textures.is_empty()
            || !self.storage_textures.is_empty()
    }

    fn binding_count(&self) -> usize {
        self.storage_buffers.len() + self.uniform_buffers.len() + self.textures.len() + self.storage_textures.len()
    }
}

struct ResolvedStorageBuffer {
    binding: u32,
    read_only: bool,
    buffer: GpuBufferId,
}

struct ResolvedUniformBuffer {
    binding: u32,
    buffer: GpuBufferId,
}

struct ResolvedTexture {
    binding: u32,
    name: String,
    sample_type: TextureSampleClass,
    texture: GpuTextureId,
}

struct ResolvedStorageTexture {
    binding: u32,
    format: RhiTextureFormat,
    texture: GpuTextureId,
}

fn build_dispatch_plan(
    dispatch: &PendingDispatch,
    shaders: &mut ComputeShaderRegistry,
    compute_buffers: &mut ComputeBufferRegistry,
    context: &mut ComputeDispatchContext<'_>,
) -> Result<DispatchPlan, ComputeDispatchError> {
    let gpu = context.gpu;
    let buffer_store = &mut *context.buffer_store;
    let texture_store = &mut *context.texture_store;
    let runtime_textures = &mut *context.runtime_textures;
    let render_textures = &mut *context.render_textures;
    let entry = shaders
        .get_mut(dispatch.shader_handle)
        .ok_or(ComputeDispatchError::InvalidShaderHandle)?;
    let module = entry.module.ok_or(ComputeDispatchError::MissingShaderModule)?;
    let kernel = entry
        .kernels
        .get(dispatch.kernel_index)
        .ok_or(ComputeDispatchError::InvalidKernelIndex)?;
    let kernel_name = kernel.name.clone();
    let active_bindings = kernel.bindings.clone();
    let bind_group_layout = kernel.bind_group_layout;
    let pipeline = kernel.pipeline;

    let active_storage_layouts = entry
        .storage_buffer_layouts
        .iter()
        .filter(|layout| active_bindings.contains(&layout.binding));
    let mut storage_buffers = Vec::new();
    for layout in active_storage_layouts {
        let Some(bits) = entry.buffer_bindings.get(&layout.name) else {
            return Err(ComputeDispatchError::MissingBufferBinding {
                name: layout.name.clone(),
            });
        };
        let Some(handle) = Handle::<ComputeBufferEntry>::from_bits(*bits) else {
            return Err(ComputeDispatchError::InvalidBufferHandle {
                name: layout.name.clone(),
            });
        };
        let Some(buffer) = compute_buffers.ensure_gpu_buffer(handle, gpu, buffer_store) else {
            return Err(ComputeDispatchError::InvalidBufferHandle {
                name: layout.name.clone(),
            });
        };
        storage_buffers.push(ResolvedStorageBuffer {
            binding: layout.binding,
            read_only: layout.read_only,
            buffer,
        });
    }

    let uniform_buffer = ensure_uniform_buffer(entry, gpu, buffer_store)?;
    let uniform_buffers = entry
        .uniform_layouts
        .iter()
        .filter(|layout| active_bindings.contains(&layout.binding))
        .map(|layout| {
            let buffer = uniform_buffer.ok_or_else(|| ComputeDispatchError::EmptyUniformData {
                name: layout.name.clone(),
            })?;
            Ok(ResolvedUniformBuffer {
                binding: layout.binding,
                buffer,
            })
        })
        .collect::<Result<Vec<_>, ComputeDispatchError>>()?;

    let active_texture_layouts = entry
        .texture_layouts
        .iter()
        .filter(|layout| active_bindings.contains(&layout.binding));
    let mut textures = Vec::new();
    for layout in active_texture_layouts {
        let Some(bits) = entry.texture_bindings.get(&layout.name) else {
            return Err(ComputeDispatchError::MissingTextureBinding {
                name: layout.name.clone(),
            });
        };
        let Some(handle) = Handle::<RuntimeTextureEntry>::from_bits(*bits) else {
            return Err(ComputeDispatchError::InvalidTextureHandle {
                name: layout.name.clone(),
            });
        };
        let Some(texture) = runtime_textures.ensure_gpu_texture(handle, gpu, texture_store) else {
            return Err(ComputeDispatchError::InvalidTextureHandle {
                name: layout.name.clone(),
            });
        };
        textures.push(ResolvedTexture {
            binding: layout.binding,
            name: layout.name.clone(),
            sample_type: layout.sample_type,
            texture,
        });
    }

    let active_storage_texture_layouts = entry
        .storage_texture_layouts
        .iter()
        .filter(|layout| active_bindings.contains(&layout.binding));
    let mut storage_textures = Vec::new();
    for layout in active_storage_texture_layouts {
        let handle = storage_texture_binding(entry, layout)?;
        let invalid = || ComputeDispatchError::InvalidStorageTextureHandle {
            name: layout.name.clone(),
        };
        check_storage_render_texture(layout, render_textures.get(handle).ok_or_else(invalid)?)?;
        let target = render_textures
            .ensure_gpu_target(handle, gpu, texture_store)
            .ok_or_else(invalid)?;
        storage_textures.push(ResolvedStorageTexture {
            binding: layout.binding,
            format: texture_format_to_rhi(layout.format),
            texture: target.color_texture,
        });
    }

    Ok(DispatchPlan {
        module,
        kernel_name,
        bind_group_layout,
        pipeline,
        storage_buffers,
        uniform_buffers,
        textures,
        storage_textures,
    })
}

/// The render texture the script bound to the storage texture binding `layout`.
fn storage_texture_binding(
    entry: &ComputeShaderEntry,
    layout: &ComputeStorageTextureLayout,
) -> Result<Handle<RenderTextureEntry>, ComputeDispatchError> {
    let bits = entry.storage_texture_bindings.get(&layout.name).ok_or_else(|| {
        ComputeDispatchError::MissingStorageTextureBinding {
            name: layout.name.clone(),
        }
    })?;
    Handle::from_bits(*bits).ok_or_else(|| ComputeDispatchError::InvalidStorageTextureHandle {
        name: layout.name.clone(),
    })
}

/// Checks that `texture` can be bound to the storage texture binding
/// `layout`: single sample, and of the format the shader declares.
fn check_storage_render_texture(
    layout: &ComputeStorageTextureLayout,
    texture: &RenderTextureEntry,
) -> Result<(), ComputeDispatchError> {
    if RenderTextureState::of(texture).sample_count != 1 {
        return Err(ComputeDispatchError::MultisampledStorageTexture {
            name: layout.name.clone(),
        });
    }
    check_storage_format(layout, texture_format_to_rhi(texture.format))
}

/// Checks that a texture of `found` format can be bound to the storage
/// texture binding `layout`, which binds exactly the format it declares.
fn check_storage_format(
    layout: &ComputeStorageTextureLayout,
    found: RhiTextureFormat,
) -> Result<(), ComputeDispatchError> {
    let expected = texture_format_to_rhi(layout.format);
    if found != expected {
        return Err(ComputeDispatchError::StorageTextureFormatMismatch {
            name: layout.name.clone(),
            expected,
            found,
        });
    }
    Ok(())
}

fn storage_texture_layout_entry(binding: u32, format: RhiTextureFormat) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::StorageTexture {
            access: StorageTextureAccess::WriteOnly,
            format,
            view_dimension: TextureViewDimension::D2,
        },
        count: None,
    }
}

fn ensure_uniform_buffer(
    entry: &mut ComputeShaderEntry,
    gpu: &GpuDevice,
    buffer_store: &mut BufferStore,
) -> Result<Option<GpuBufferId>, ComputeDispatchError> {
    if entry.uniform_layouts.is_empty() {
        return Ok(None);
    }
    if entry.uniform_data.is_empty() {
        return Ok(None);
    }

    let usage = BufferUsages::UNIFORM | BufferUsages::COPY_DST;
    match entry.uniform_buffer {
        Some(buffer) => {
            if entry.uniform_dirty {
                buffer_store.write(gpu, buffer, 0, &entry.uniform_data)?;
                entry.uniform_dirty = false;
            }
            Ok(Some(buffer))
        }
        None => {
            let buffer = buffer_store.create_init(gpu, "compute_uniforms", &entry.uniform_data, usage);
            entry.uniform_buffer = Some(buffer);
            entry.uniform_dirty = false;
            Ok(Some(buffer))
        }
    }
}

fn create_compute_bind_group_layout(
    bind_groups: &mut BindGroupStore,
    gpu: &GpuDevice,
    plan: &DispatchPlan,
) -> Result<GpuBindGroupLayoutId, ComputeDispatchError> {
    let mut entries = Vec::with_capacity(plan.binding_count());
    for uniform in &plan.uniform_buffers {
        entries.push(BindGroupLayoutEntry {
            binding: uniform.binding,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    for storage in &plan.storage_buffers {
        entries.push(BindGroupLayoutEntry {
            binding: storage.binding,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Storage {
                    read_only: storage.read_only,
                },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    for texture in &plan.textures {
        entries.push(BindGroupLayoutEntry {
            binding: texture.binding,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Texture {
                sample_type: texture_sample_type(&texture.name, texture.sample_type)?,
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        });
    }
    for storage in &plan.storage_textures {
        entries.push(storage_texture_layout_entry(storage.binding, storage.format));
    }
    entries.sort_by_key(|entry| entry.binding);
    ensure_unique_bindings(entries.iter().map(|entry| entry.binding))?;
    Ok(bind_groups.create_layout(
        gpu,
        &BindGroupLayoutDescriptor::new(entries).with_label("compute_dispatch"),
    ))
}

fn create_compute_bind_group(
    bind_groups: &mut BindGroupStore,
    gpu: &GpuDevice,
    layout: GpuBindGroupLayoutId,
    plan: &DispatchPlan,
    buffer_store: &BufferStore,
    texture_store: &TextureStore,
    sampler_cache: &SamplerCache,
) -> Result<GpuBindGroupId, ComputeDispatchError> {
    let mut entries = Vec::with_capacity(plan.binding_count());
    for uniform in &plan.uniform_buffers {
        entries.push(CachedBindGroupEntry::Buffer {
            binding: uniform.binding,
            handle: uniform.buffer,
        });
    }
    for storage in &plan.storage_buffers {
        entries.push(CachedBindGroupEntry::Buffer {
            binding: storage.binding,
            handle: storage.buffer,
        });
    }
    for (binding, handle) in plan
        .textures
        .iter()
        .map(|texture| (texture.binding, texture.texture))
        .chain(
            plan.storage_textures
                .iter()
                .map(|storage| (storage.binding, storage.texture)),
        )
    {
        entries.push(CachedBindGroupEntry::TextureView { binding, handle });
    }
    entries.sort_by_key(|entry| match entry {
        CachedBindGroupEntry::Buffer { binding, .. }
        | CachedBindGroupEntry::TextureView { binding, .. }
        | CachedBindGroupEntry::Sampler { binding, .. } => *binding,
    });
    ensure_unique_bindings(entries.iter().map(|entry| match entry {
        CachedBindGroupEntry::Buffer { binding, .. }
        | CachedBindGroupEntry::TextureView { binding, .. }
        | CachedBindGroupEntry::Sampler { binding, .. } => *binding,
    }))?;
    bind_groups
        .create_group(gpu, layout, &entries, buffer_store, texture_store, sampler_cache)
        .map_err(ComputeDispatchError::Gpu)
}

fn texture_sample_type(name: &str, sample_type: TextureSampleClass) -> Result<TextureSampleType, ComputeDispatchError> {
    match sample_type {
        TextureSampleClass::Float => Ok(TextureSampleType::Float { filterable: false }),
        TextureSampleClass::Uint => Ok(TextureSampleType::Uint),
        TextureSampleClass::Sint => Ok(TextureSampleType::Sint),
        TextureSampleClass::Depth => Err(ComputeDispatchError::UnsupportedBinding {
            name: name.to_string(),
            reason: "depth textures cannot bind as non-filtering float compute textures".to_string(),
        }),
    }
}

fn ensure_unique_bindings(bindings: impl Iterator<Item = u32>) -> Result<(), ComputeDispatchError> {
    let mut last = None;
    for binding in bindings {
        if last == Some(binding) {
            return Err(ComputeDispatchError::DuplicateBinding { binding });
        }
        last = Some(binding);
    }
    Ok(())
}

/// Resource and uniform overrides supplied by a render-graph compute pass.
pub struct GraphComputeOverrides<'a> {
    pub buffers: &'a [(String, &'a crate::api::Buffer)],
    pub textures: &'a [(String, &'a crate::api::TextureView)],
    /// The pass's texture writes, each named after its graph texture: a
    /// write binds the storage texture binding of the same name.
    pub storage_textures: &'a [(String, &'a crate::api::TextureView, RhiTextureFormat)],
    pub floats: &'a [(String, f32)],
    pub vectors: &'a [(String, [f32; 4])],
    pub matrices: &'a [(String, [[f32; 4]; 4])],
}

/// Record a compute shader dispatch directly into an active render-graph
/// [`crate::api::ComputePass`], resolving graph buffers, graph textures,
/// pass globals, and fallback shader bindings. Each storage texture binding
/// takes the graph write of its name, else the render texture the shader's
/// storage texture binding names.
#[expect(
    clippy::too_many_arguments,
    reason = "bridges compute shader registry and active render-graph pass resources"
)]
pub fn record_compute_dispatch_into_pass(
    pass: &mut crate::api::ComputePass<'_>,
    gpu: &GpuDevice,
    shader_modules: &ShaderModuleStore,
    shaders: &ComputeShaderRegistry,
    compute_buffers: Option<&ComputeBufferRegistry>,
    buffer_store: &BufferStore,
    texture_store: &TextureStore,
    runtime_textures: Option<&RuntimeTextureRegistry>,
    render_textures: Option<&RenderTextureRegistry>,
    shader_handle: ComputeShaderHandle,
    kernel_name: &str,
    groups: [u32; 3],
    overrides: &GraphComputeOverrides<'_>,
) -> Result<(), ComputeDispatchError> {
    let entry = shaders
        .get(shader_handle)
        .ok_or(ComputeDispatchError::InvalidShaderHandle)?;
    let module_id = entry.module.ok_or(ComputeDispatchError::MissingShaderModule)?;
    let module = shader_modules.get(module_id).map_err(ComputeDispatchError::Gpu)?;
    let kernel = entry
        .kernels
        .iter()
        .find(|k| k.name == kernel_name)
        .ok_or(ComputeDispatchError::InvalidKernelIndex)?;
    let active_bindings = &kernel.bindings;

    // Build uniform payload with per-pass global overrides patched in.
    let mut uniform_bytes = entry.uniform_data.clone();
    let mut uniform_buf_owned: Option<crate::api::Buffer> = None;
    let active_uniform_layouts: Vec<_> = entry
        .uniform_layouts
        .iter()
        .filter(|layout| active_bindings.contains(&layout.binding))
        .collect();
    if !active_uniform_layouts.is_empty() {
        for (name, value) in overrides.floats {
            if let Some(&(offset, size)) = entry.uniforms.get(name)
                && size >= 4
                && offset + 4 <= uniform_bytes.len()
            {
                uniform_bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        for (name, value) in overrides.vectors {
            if let Some(&(offset, size)) = entry.uniforms.get(name)
                && size >= 16
                && offset + 16 <= uniform_bytes.len()
            {
                uniform_bytes[offset..offset + 16].copy_from_slice(bytemuck::bytes_of(value));
            }
        }
        for (name, value) in overrides.matrices {
            if let Some(&(offset, size)) = entry.uniforms.get(name)
                && size >= 64
                && offset + 64 <= uniform_bytes.len()
            {
                uniform_bytes[offset..offset + 64].copy_from_slice(bytemuck::bytes_of(value));
            }
        }
        if uniform_bytes.is_empty() {
            return Err(ComputeDispatchError::EmptyUniformData {
                name: active_uniform_layouts[0].name.clone(),
            });
        }
        let buf = gpu
            .create_buffer_init(&crate::api::BufferInitDescriptor {
                label: Some("render_graph_compute_uniforms"),
                contents: &uniform_bytes,
                usage: BufferUsages::UNIFORM,
            })
            .map_err(ComputeDispatchError::Gpu)?;
        uniform_buf_owned = Some(buf);
    }

    // Resolve storage buffers (named graph override -> positional graph buffer -> ComputeBufferRegistry).
    let mut resolved_buffers: Vec<(u32, bool, &crate::api::Buffer)> = Vec::new();
    let mut next_positional_buffer = 0usize;
    for layout in entry
        .storage_buffer_layouts
        .iter()
        .filter(|layout| active_bindings.contains(&layout.binding))
    {
        let resolved = overrides
            .buffers
            .iter()
            .find(|(name, _)| name == &layout.name)
            .map(|(_, buf)| *buf)
            .or_else(|| {
                let bits = entry.buffer_bindings.get(&layout.name)?;
                let handle = Handle::<ComputeBufferEntry>::from_bits(*bits)?;
                let cb = compute_buffers?.get(handle)?;
                let gpu_id = cb.gpu_buffer?;
                buffer_store.get(gpu_id).ok()
            })
            .or_else(|| {
                let entry_buf = overrides.buffers.get(next_positional_buffer).map(|(_, buf)| *buf);
                next_positional_buffer += 1;
                entry_buf
            })
            .ok_or_else(|| ComputeDispatchError::MissingBufferBinding {
                name: layout.name.clone(),
            })?;
        resolved_buffers.push((layout.binding, layout.read_only, resolved));
    }

    // Resolve textures (named graph override -> RuntimeTextureRegistry -> positional graph texture).
    let mut resolved_textures: Vec<(u32, TextureSampleType, &crate::api::TextureView)> = Vec::new();
    let mut next_positional_texture = 0usize;
    for layout in entry
        .texture_layouts
        .iter()
        .filter(|layout| active_bindings.contains(&layout.binding))
    {
        let sample_type = texture_sample_type(&layout.name, layout.sample_type)?;
        let resolved = overrides
            .textures
            .iter()
            .find(|(name, _)| name == &layout.name)
            .map(|(_, view)| *view)
            .or_else(|| {
                let bits = entry.texture_bindings.get(&layout.name)?;
                let handle = Handle::<RuntimeTextureEntry>::from_bits(*bits)?;
                let rt = runtime_textures?.get(handle)?;
                let gpu_id = crate::engine::RuntimeTextureState::of(rt).gpu_texture?;
                texture_store.view(gpu_id).ok()
            })
            .or_else(|| {
                let tex = overrides.textures.get(next_positional_texture).map(|(_, view)| *view);
                next_positional_texture += 1;
                tex
            })
            .ok_or_else(|| ComputeDispatchError::MissingTextureBinding {
                name: layout.name.clone(),
            })?;
        resolved_textures.push((layout.binding, sample_type, resolved));
    }

    // Build layout entries and bind group entries.
    let mut layout_entries: Vec<BindGroupLayoutEntry> = Vec::new();
    for uniform in &active_uniform_layouts {
        layout_entries.push(BindGroupLayoutEntry {
            binding: uniform.binding,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    for &(binding, read_only, _) in &resolved_buffers {
        layout_entries.push(BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    for &(binding, sample_type, _) in &resolved_textures {
        layout_entries.push(BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Texture {
                sample_type,
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        });
    }
    // Resolve storage textures (graph write named after the binding -> RenderTextureRegistry).
    let mut resolved_storage_textures: Vec<(u32, &crate::api::TextureView)> = Vec::new();
    for layout in entry
        .storage_texture_layouts
        .iter()
        .filter(|layout| active_bindings.contains(&layout.binding))
    {
        let view = match overrides
            .storage_textures
            .iter()
            .find(|(name, ..)| name == &layout.name)
        {
            Some(&(_, view, format)) => {
                check_storage_format(layout, format)?;
                view
            }
            None => {
                let handle = storage_texture_binding(entry, layout)?;
                let invalid = || ComputeDispatchError::InvalidStorageTextureHandle {
                    name: layout.name.clone(),
                };
                let texture = render_textures
                    .and_then(|textures| textures.get(handle))
                    .ok_or_else(invalid)?;
                check_storage_render_texture(layout, texture)?;
                let color_texture = RenderTextureState::of(texture).color_texture.ok_or_else(invalid)?;
                texture_store.view(color_texture).map_err(|_| invalid())?
            }
        };
        layout_entries.push(storage_texture_layout_entry(
            layout.binding,
            texture_format_to_rhi(layout.format),
        ));
        resolved_storage_textures.push((layout.binding, view));
    }

    layout_entries.sort_by_key(|entry| entry.binding);
    ensure_unique_bindings(layout_entries.iter().map(|entry| entry.binding))?;

    let bind_group_layout = if !layout_entries.is_empty() {
        Some(
            gpu.create_bind_group_layout(
                &BindGroupLayoutDescriptor::new(layout_entries).with_label("render_graph_compute_bgl"),
            )
            .map_err(ComputeDispatchError::Gpu)?,
        )
    } else {
        None
    };

    let layout_slice = bind_group_layout.as_ref().map(Some);
    let pipeline_layout = gpu
        .create_pipeline_layout(&crate::api::PipelineLayoutDescriptor {
            label: Some("render_graph_compute_pl"),
            bind_group_layouts: layout_slice.as_slice(),
            immediate_size: 0,
        })
        .map_err(ComputeDispatchError::Gpu)?;

    let pipeline = gpu
        .create_compute_pipeline(&crate::api::ComputePipelineDescriptor {
            label: Some("render_graph_compute_pipeline"),
            layout: Some(&pipeline_layout),
            module,
            entry_point: Some(kernel_name),
            compilation_options: crate::api::PipelineCompilationOptions::default(),
            cache: None,
        })
        .map_err(ComputeDispatchError::Gpu)?;

    let bind_group = if let Some(layout) = bind_group_layout.as_ref() {
        let mut bg_entries: Vec<crate::api::BindGroupEntry<'_>> = Vec::new();
        if let Some(ref uniform_buf) = uniform_buf_owned {
            for uniform in &active_uniform_layouts {
                bg_entries.push(crate::api::BindGroupEntry {
                    binding: uniform.binding,
                    resource: uniform_buf.as_entire_binding(),
                });
            }
        }
        for &(binding, _, buf) in &resolved_buffers {
            bg_entries.push(crate::api::BindGroupEntry {
                binding,
                resource: buf.as_entire_binding(),
            });
        }
        for &(binding, _, view) in &resolved_textures {
            bg_entries.push(crate::api::BindGroupEntry {
                binding,
                resource: crate::api::BindingResource::TextureView(view),
            });
        }
        for &(binding, view) in &resolved_storage_textures {
            bg_entries.push(crate::api::BindGroupEntry {
                binding,
                resource: crate::api::BindingResource::TextureView(view),
            });
        }
        bg_entries.sort_by_key(|entry| entry.binding);
        Some(
            gpu.create_bind_group(&crate::api::BindGroupDescriptor {
                label: Some("render_graph_compute_bg"),
                layout,
                entries: &bg_entries,
            })
            .map_err(ComputeDispatchError::Gpu)?,
        )
    } else {
        None
    };

    pass.set_pipeline(&pipeline);
    if let Some(ref bg) = bind_group {
        pass.set_bind_group(0, bg, &[]);
    }
    pass.dispatch_workgroups(groups[0], groups[1], groups[2]);
    Ok(())
}
