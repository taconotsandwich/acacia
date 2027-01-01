mod graph;

use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_ecs::Resource;

pub use graph::{GraphComputeOverrides, record_compute_dispatch_into_pass};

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
use crate::engine::{RuntimeRenderTextureState, texture_format_to_rhi};
use crate::handle::{
    GpuBindGroupId, GpuBindGroupLayoutId, GpuBufferId, GpuComputePipelineId, GpuShaderModuleId, GpuTextureId,
};
use crate::pipeline_cache::{CachedComputePipelineDesc, PipelineCache};
use crate::runtime_render_texture::{RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry};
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
    pub runtime_render_textures: &'a mut RuntimeRenderTextureRegistry,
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

    if result.is_ok() {
        for storage in &plan.storage_textures {
            context.runtime_render_textures.mark_written(storage.render_texture);
        }
    }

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
    render_texture: Handle<RuntimeRenderTextureEntry>,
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
    let runtime_render_textures = &mut *context.runtime_render_textures;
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
        let Some(binding) = entry.texture_bindings.get(&layout.name) else {
            return Err(ComputeDispatchError::MissingTextureBinding {
                name: layout.name.clone(),
            });
        };
        let texture = match texture_ref_parts(binding.texture) {
            TextureRefParts::Nil => {
                return Err(ComputeDispatchError::InvalidTextureHandle {
                    name: layout.name.clone(),
                });
            }
            TextureRefParts::RuntimeTexture(bits) => {
                let Some(handle) = Handle::<RuntimeTextureEntry>::from_bits(bits) else {
                    return Err(ComputeDispatchError::InvalidTextureHandle {
                        name: layout.name.clone(),
                    });
                };
                runtime_textures
                    .ensure_gpu_texture(handle, gpu, texture_store)
                    .ok_or_else(|| ComputeDispatchError::InvalidTextureHandle {
                        name: layout.name.clone(),
                    })?
            }
            TextureRefParts::RuntimeRenderTexture(bits) => {
                let Some(handle) = Handle::<RuntimeRenderTextureEntry>::from_bits(bits) else {
                    return Err(ComputeDispatchError::InvalidTextureHandle {
                        name: layout.name.clone(),
                    });
                };
                runtime_render_textures
                    .ensure_gpu_target(handle, gpu, texture_store)
                    .map(|target| target.color_texture)
                    .ok_or_else(|| ComputeDispatchError::InvalidTextureHandle {
                        name: layout.name.clone(),
                    })?
            }
            TextureRefParts::Texture(_) | TextureRefParts::RenderTexture(_) => {
                if let Some(reason) = &binding.resolve_error {
                    return Err(ComputeDispatchError::TextureAssetUnresolved {
                        name: layout.name.clone(),
                        reason: reason.clone(),
                    });
                }
                binding
                    .resolved
                    .ok_or_else(|| ComputeDispatchError::TextureAssetUnresolved {
                        name: layout.name.clone(),
                        reason: "texture asset is not resolved yet".to_string(),
                    })?
            }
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
        check_storage_runtime_render_texture(layout, runtime_render_textures.get(handle).ok_or_else(invalid)?)?;
        let target = runtime_render_textures
            .ensure_gpu_target(handle, gpu, texture_store)
            .ok_or_else(invalid)?;
        storage_textures.push(ResolvedStorageTexture {
            binding: layout.binding,
            format: texture_format_to_rhi(layout.format),
            texture: target.color_texture,
            render_texture: handle,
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
) -> Result<Handle<RuntimeRenderTextureEntry>, ComputeDispatchError> {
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
fn check_storage_runtime_render_texture(
    layout: &ComputeStorageTextureLayout,
    texture: &RuntimeRenderTextureEntry,
) -> Result<(), ComputeDispatchError> {
    if RuntimeRenderTextureState::of(texture).sample_count != 1 {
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
