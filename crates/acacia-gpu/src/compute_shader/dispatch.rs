/// A pending compute dispatch recorded by FFI, consumed by the render system.
#[derive(Debug, Clone)]
pub struct PendingDispatch {
    pub shader_handle: ComputeShaderHandle,
    pub kernel_index: usize,
    pub groups: [u32; 3],
}

/// Queue of deferred compute dispatches recorded by FFI calls.
pub struct ComputeDispatchQueue {
    pending: Vec<PendingDispatch>,
}

fn drain_vec_preserving_capacity<T>(source: &mut Vec<T>) -> Vec<T> {
    let mut drained = Vec::with_capacity(source.len());
    drained.append(source);
    drained
}

impl Resource for ComputeDispatchQueue {}

impl ComputeDispatchQueue {
    pub fn new() -> Self {
        Self {
            pending: Vec::new(),
        }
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
    pub runtime_textures: &'a mut Tex2DRegistry,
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

fn execute_single_dispatch(
    dispatch: &PendingDispatch,
    shaders: &mut ComputeShaderRegistry,
    compute_buffers: &mut ComputeBufferRegistry,
    context: &mut ComputeDispatchContext<'_>,
) -> Result<(), ComputeDispatchError> {
    let plan = build_dispatch_plan(
        dispatch,
        shaders,
        compute_buffers,
        context.gpu,
        context.buffer_store,
        context.texture_store,
        context.runtime_textures,
    )?;

    let layout_handle = if plan.has_bindings() {
        Some(match plan.bind_group_layout {
            Some(layout) => layout,
            None => {
                let layout =
                    create_compute_bind_group_layout(context.bind_groups, context.gpu, &plan)?;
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
            let desc = ComputePipelineDescriptor {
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
        let mut encoder =
            context
                .gpu
                .device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("compute_dispatch"),
                });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("compute_dispatch"),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline_ref);
            if let Some(bind_group) = bind_group {
                let bind_group_ref = context.bind_groups.get_group(bind_group)?;
                pass.set_bind_group(0, bind_group_ref, &[]);
            }
            pass.dispatch_workgroups(dispatch.groups[0], dispatch.groups[1], dispatch.groups[2]);
        }
        context.gpu.submit(encoder.finish());
        Ok(())
    })();

    if let Some(bind_group) = bind_group {
        let _ = context.bind_groups.destroy_group(bind_group);
    }

    result
}

struct DispatchPlan {
    module: crate::ShaderModuleHandle,
    kernel_name: String,
    bind_group_layout: Option<BindGroupLayoutHandle>,
    pipeline: Option<crate::ComputePipelineHandle>,
    storage_buffers: Vec<ResolvedStorageBuffer>,
    uniform_buffers: Vec<ResolvedUniformBuffer>,
    textures: Vec<ResolvedTexture>,
}

impl DispatchPlan {
    fn has_bindings(&self) -> bool {
        !self.storage_buffers.is_empty()
            || !self.uniform_buffers.is_empty()
            || !self.textures.is_empty()
    }
}

struct ResolvedStorageBuffer {
    binding: u32,
    read_only: bool,
    buffer: BufferHandle,
}

struct ResolvedUniformBuffer {
    binding: u32,
    buffer: BufferHandle,
}

struct ResolvedTexture {
    binding: u32,
    sample_type: ComputeTextureSampleType,
    texture: TextureHandle,
}

fn build_dispatch_plan(
    dispatch: &PendingDispatch,
    shaders: &mut ComputeShaderRegistry,
    compute_buffers: &mut ComputeBufferRegistry,
    gpu: &GpuDevice,
    buffer_store: &mut BufferStore,
    texture_store: &mut TextureStore,
    runtime_textures: &mut Tex2DRegistry,
) -> Result<DispatchPlan, ComputeDispatchError> {
    let entry = shaders
        .get_mut(dispatch.shader_handle)
        .ok_or(ComputeDispatchError::InvalidShaderHandle)?;
    let module = entry
        .module
        .ok_or(ComputeDispatchError::MissingShaderModule)?;
    let kernel = entry
        .kernels
        .get(dispatch.kernel_index)
        .ok_or(ComputeDispatchError::InvalidKernelIndex)?;
    let kernel_name = kernel.name.clone();
    let bind_group_layout = kernel.bind_group_layout;
    let pipeline = kernel.pipeline;
    let kernel_count = entry.kernels.len();

    if let Some(binding) = entry.unsupported_bindings.iter().find(|binding| {
        binding_used_by_kernel(&entry.source, &kernel_name, &binding.name, kernel_count)
    }) {
        return Err(ComputeDispatchError::UnsupportedBinding {
            name: binding.name.clone(),
            reason: binding.reason.clone(),
        });
    }

    let active_storage_layouts = entry.storage_buffer_layouts.iter().filter(|layout| {
        binding_used_by_kernel(&entry.source, &kernel_name, &layout.name, kernel_count)
    });
    let mut storage_buffers = Vec::new();
    for layout in active_storage_layouts {
        let Some(bits) = entry.buffer_bindings.get(&layout.name) else {
            return Err(ComputeDispatchError::MissingBufferBinding {
                name: layout.name.clone(),
            });
        };
        let handle: Handle<ComputeBufferEntry> = unsafe { Handle::from_bits(*bits) };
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
        .filter(|layout| {
            binding_used_by_kernel(&entry.source, &kernel_name, &layout.name, kernel_count)
        })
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

    let active_texture_layouts = entry.texture_layouts.iter().filter(|layout| {
        binding_used_by_kernel(&entry.source, &kernel_name, &layout.name, kernel_count)
    });
    let mut textures = Vec::new();
    for layout in active_texture_layouts {
        let Some(bits) = entry.texture_bindings.get(&layout.name) else {
            return Err(ComputeDispatchError::MissingTextureBinding {
                name: layout.name.clone(),
            });
        };
        let handle: Handle<RuntimeTexture> = unsafe { Handle::from_bits(*bits) };
        let Some(texture) = runtime_textures.ensure_gpu_texture(handle, gpu, texture_store) else {
            return Err(ComputeDispatchError::InvalidTextureHandle {
                name: layout.name.clone(),
            });
        };
        textures.push(ResolvedTexture {
            binding: layout.binding,
            sample_type: layout.sample_type,
            texture,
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
    })
}

fn ensure_uniform_buffer(
    entry: &mut ComputeShaderEntry,
    gpu: &GpuDevice,
    buffer_store: &mut BufferStore,
) -> Result<Option<BufferHandle>, ComputeDispatchError> {
    if entry.uniform_layouts.is_empty() {
        return Ok(None);
    }
    if entry.uniform_data.is_empty() {
        return Ok(None);
    }

    let usage = wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST;
    match entry.uniform_buffer {
        Some(buffer) => {
            if entry.uniform_dirty {
                buffer_store.write(gpu, buffer, 0, &entry.uniform_data)?;
                entry.uniform_dirty = false;
            }
            Ok(Some(buffer))
        }
        None => {
            let buffer =
                buffer_store.create_init(gpu, "compute_uniforms", &entry.uniform_data, usage);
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
) -> Result<BindGroupLayoutHandle, ComputeDispatchError> {
    let mut entries = Vec::with_capacity(
        plan.storage_buffers.len() + plan.uniform_buffers.len() + plan.textures.len(),
    );
    for uniform in &plan.uniform_buffers {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: uniform.binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    for storage in &plan.storage_buffers {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: storage.binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage {
                    read_only: storage.read_only,
                },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    for texture in &plan.textures {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: texture.binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Texture {
                sample_type: texture_sample_type(texture.sample_type),
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        });
    }
    entries.sort_by_key(|entry| entry.binding);
    ensure_unique_bindings(entries.iter().map(|entry| entry.binding))?;
    Ok(bind_groups.create_layout(
        gpu,
        &wgpu::BindGroupLayoutDescriptor {
            label: Some("compute_dispatch"),
            entries: &entries,
        },
    ))
}

fn create_compute_bind_group(
    bind_groups: &mut BindGroupStore,
    gpu: &GpuDevice,
    layout: BindGroupLayoutHandle,
    plan: &DispatchPlan,
    buffer_store: &BufferStore,
    texture_store: &TextureStore,
    sampler_cache: &SamplerCache,
) -> Result<crate::BindGroupHandle, ComputeDispatchError> {
    let mut entries = Vec::with_capacity(
        plan.storage_buffers.len() + plan.uniform_buffers.len() + plan.textures.len(),
    );
    for uniform in &plan.uniform_buffers {
        entries.push(BindGroupEntry::Buffer {
            binding: uniform.binding,
            handle: uniform.buffer,
        });
    }
    for storage in &plan.storage_buffers {
        entries.push(BindGroupEntry::Buffer {
            binding: storage.binding,
            handle: storage.buffer,
        });
    }
    for texture in &plan.textures {
        entries.push(BindGroupEntry::TextureView {
            binding: texture.binding,
            handle: texture.texture,
        });
    }
    entries.sort_by_key(|entry| match entry {
        BindGroupEntry::Buffer { binding, .. }
        | BindGroupEntry::TextureView { binding, .. }
        | BindGroupEntry::Sampler { binding, .. } => *binding,
    });
    ensure_unique_bindings(entries.iter().map(|entry| match entry {
        BindGroupEntry::Buffer { binding, .. }
        | BindGroupEntry::TextureView { binding, .. }
        | BindGroupEntry::Sampler { binding, .. } => *binding,
    }))?;
    bind_groups
        .create_group(
            gpu,
            layout,
            &entries,
            buffer_store,
            texture_store,
            sampler_cache,
        )
        .map_err(ComputeDispatchError::Gpu)
}

fn texture_sample_type(sample_type: ComputeTextureSampleType) -> wgpu::TextureSampleType {
    match sample_type {
        ComputeTextureSampleType::Float => wgpu::TextureSampleType::Float { filterable: false },
        ComputeTextureSampleType::Uint => wgpu::TextureSampleType::Uint,
        ComputeTextureSampleType::Sint => wgpu::TextureSampleType::Sint,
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
