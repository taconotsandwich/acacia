use std::sync::Arc;

use crate::{
    access::SubmissionCatalog,
    validation::{
        DynamicBinding, ResolvedBindGroup, ResolvedBindGroupLayout, ResolvedBuffer,
        ResolvedComputePipeline, ResolvedQuerySet, ResolvedRenderPipeline, ResolvedSampler,
        ResolvedTexture, ResolvedTextureView, TextureSubresourceRange, ValidationResolver,
    },
    BindGroupEntry, BindGroupHandle, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindGroupLayoutHandle, BindingResource, BindingType, BufferDescriptor, BufferHandle,
    BufferUsages, ColorAttachment, CommandPacket, ComputeCommand, ComputePassPacket,
    ComputePipelineDescriptor, ComputePipelineHandle, DepthStencilAttachment, Extent3d,
    FrameOperation, Handle, MemoryIntent, ObjectKind, OrderedSubmission, QuerySetDescriptor,
    QuerySetHandle, QueryType, RenderCommand, RenderPassDescriptor, RenderPassPacket,
    RenderPipelineDescriptor, RenderPipelineHandle, RhiError, RhiResult, SamplerHandle,
    ShaderEntryPointId, ShaderHandle, ShaderStages, TextureAspect, TextureDescriptor,
    TextureDimension, TextureFormat, TextureHandle, TextureUsages, TextureViewDescriptor,
    TextureViewDimension, TextureViewHandle, TransferCommand, TransferPacket, VertexBufferLayout,
    VertexState,
};

#[derive(Default)]
pub(super) struct FakeCatalog {
    buffers: Vec<ResolvedBuffer>,
    textures: Vec<ResolvedTexture>,
    texture_views: Vec<ResolvedTextureView>,
    bind_group_layouts: Vec<ResolvedBindGroupLayout>,
    bind_groups: Vec<ResolvedBindGroup>,
    bind_group_entries: Vec<Arc<[BindGroupEntry]>>,
    render_pipelines: Vec<ResolvedRenderPipeline>,
    compute_pipelines: Vec<ResolvedComputePipeline>,
    query_sets: Vec<ResolvedQuerySet>,
}

impl FakeCatalog {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn add_buffer(&mut self, size: u64, usage: BufferUsages) -> BufferHandle {
        self.buffers.push(ResolvedBuffer {
            descriptor: Arc::new(BufferDescriptor {
                label: None,
                size,
                usage,
                memory: MemoryIntent::GpuOnly,
            }),
            mapped: false,
        });
        slot(self.buffers.len() - 1)
    }

    pub(super) fn add_texture(&mut self, descriptor: TextureDescriptor) -> TextureHandle {
        self.textures.push(ResolvedTexture {
            descriptor: Arc::new(descriptor),
        });
        slot(self.textures.len() - 1)
    }

    pub(super) fn add_texture_view(&mut self, view: ResolvedTextureView) -> TextureViewHandle {
        self.texture_views.push(view);
        slot(self.texture_views.len() - 1)
    }

    pub(super) fn add_bind_group_layout(
        &mut self,
        entries: Vec<BindGroupLayoutEntry>,
    ) -> BindGroupLayoutHandle {
        self.bind_group_layouts.push(ResolvedBindGroupLayout {
            descriptor: Arc::new(BindGroupLayoutDescriptor {
                label: None,
                entries,
            }),
        });
        slot(self.bind_group_layouts.len() - 1)
    }

    pub(super) fn add_bind_group(
        &mut self,
        layout: BindGroupLayoutHandle,
        entries: Vec<BindGroupEntry>,
        dynamic_bindings: Vec<DynamicBinding>,
    ) -> BindGroupHandle {
        let mut buffers = Vec::new();
        for entry in &entries {
            match &entry.resource {
                BindingResource::Buffer(binding) => buffers.push(binding.buffer),
                BindingResource::BufferArray(bindings) => {
                    buffers.extend(bindings.iter().map(|binding| binding.buffer));
                }
                BindingResource::Sampler(_)
                | BindingResource::SamplerArray(_)
                | BindingResource::TextureView(_)
                | BindingResource::TextureViewArray(_) => {}
            }
        }
        self.bind_groups.push(ResolvedBindGroup {
            layout,
            buffers,
            dynamic_bindings,
            buffer_sizes: Vec::new(),
        });
        self.bind_group_entries.push(entries.into());
        slot(self.bind_groups.len() - 1)
    }

    pub(super) fn add_render_pipeline(
        &mut self,
        descriptor: RenderPipelineDescriptor,
    ) -> RenderPipelineHandle {
        self.render_pipelines.push(ResolvedRenderPipeline {
            descriptor: Arc::new(descriptor),
            binding_requirements: Vec::new().into(),
        });
        slot(self.render_pipelines.len() - 1)
    }

    pub(super) fn add_compute_pipeline(
        &mut self,
        descriptor: ComputePipelineDescriptor,
    ) -> ComputePipelineHandle {
        self.compute_pipelines.push(ResolvedComputePipeline {
            descriptor: Arc::new(descriptor),
            binding_requirements: Vec::new().into(),
        });
        slot(self.compute_pipelines.len() - 1)
    }

    pub(super) fn add_query_set(&mut self, ty: QueryType, count: u32) -> QuerySetHandle {
        self.query_sets.push(ResolvedQuerySet {
            descriptor: Arc::new(QuerySetDescriptor {
                label: None,
                ty,
                count,
            }),
        });
        slot(self.query_sets.len() - 1)
    }
}

impl ValidationResolver for FakeCatalog {
    fn resolve_buffer(&self, h: BufferHandle) -> RhiResult<ResolvedBuffer> {
        lookup(&self.buffers, h, ObjectKind::Buffer)
    }

    fn resolve_texture(&self, h: TextureHandle) -> RhiResult<ResolvedTexture> {
        lookup(&self.textures, h, ObjectKind::Texture)
    }

    fn resolve_texture_view(&self, h: TextureViewHandle) -> RhiResult<ResolvedTextureView> {
        lookup(&self.texture_views, h, ObjectKind::TextureView)
    }

    fn resolve_sampler(&self, h: SamplerHandle) -> RhiResult<ResolvedSampler> {
        absent(h, ObjectKind::Sampler)
    }

    fn resolve_bind_group(&self, h: BindGroupHandle) -> RhiResult<ResolvedBindGroup> {
        lookup(&self.bind_groups, h, ObjectKind::BindGroup)
    }

    fn resolve_bind_group_layout(
        &self,
        h: BindGroupLayoutHandle,
    ) -> RhiResult<ResolvedBindGroupLayout> {
        lookup(&self.bind_group_layouts, h, ObjectKind::BindGroupLayout)
    }

    fn resolve_render_pipeline(
        &self,
        h: RenderPipelineHandle,
    ) -> RhiResult<ResolvedRenderPipeline> {
        lookup(&self.render_pipelines, h, ObjectKind::RenderPipeline)
    }

    fn resolve_compute_pipeline(
        &self,
        h: ComputePipelineHandle,
    ) -> RhiResult<ResolvedComputePipeline> {
        lookup(&self.compute_pipelines, h, ObjectKind::ComputePipeline)
    }

    fn resolve_query_set(&self, h: QuerySetHandle) -> RhiResult<ResolvedQuerySet> {
        lookup(&self.query_sets, h, ObjectKind::QuerySet)
    }
}

impl SubmissionCatalog for FakeCatalog {
    fn bind_group_entries(&self, h: BindGroupHandle) -> RhiResult<Arc<[BindGroupEntry]>> {
        lookup(&self.bind_group_entries, h, ObjectKind::BindGroup)
    }
}

pub(super) fn texture_descriptor(
    format: TextureFormat,
    dimension: TextureDimension,
    size: Extent3d,
) -> TextureDescriptor {
    TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension,
        format,
        usage: TextureUsages::COPY_SRC
            | TextureUsages::COPY_DST
            | TextureUsages::TEXTURE_BINDING
            | TextureUsages::STORAGE_BINDING
            | TextureUsages::RENDER_ATTACHMENT,
        memory: MemoryIntent::GpuOnly,
        view_formats: Vec::new(),
    }
}

pub(super) fn texture_view(
    texture: TextureHandle,
    format: TextureFormat,
    dimension: TextureViewDimension,
    aspect: TextureAspect,
    range: TextureSubresourceRange,
) -> ResolvedTextureView {
    ResolvedTextureView {
        texture,
        descriptor: Arc::new(TextureViewDescriptor {
            label: None,
            format: Some(format),
            dimension: Some(dimension),
            aspect,
            base_mip_level: range.base_mip_level,
            mip_level_count: Some(range.mip_level_count),
            base_array_layer: range.base_array_layer,
            array_layer_count: Some(range.array_layer_count),
        }),
        format,
        dimension,
        aspect,
        range,
        extent: Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: range.array_layer_count,
        },
    }
}

pub(super) fn layout_entry(
    binding: u32,
    ty: BindingType,
    count: Option<u32>,
) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::VERTEX | ShaderStages::FRAGMENT | ShaderStages::COMPUTE,
        ty,
        count,
    }
}

pub(super) fn render_pipeline(
    bind_group_layouts: Vec<BindGroupLayoutHandle>,
    buffers: Vec<VertexBufferLayout>,
) -> RenderPipelineDescriptor {
    RenderPipelineDescriptor {
        label: None,
        bind_group_layouts,
        immediate_data_size: 0,
        vertex: VertexState {
            shader: ShaderHandle::PLACEHOLDER,
            entry_point: ShaderEntryPointId::new(1, 1).expect("entry point is nonzero"),
            buffers,
            constants: Vec::new(),
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: None,
        multiview_mask: None,
    }
}

pub(super) fn compute_pipeline(
    bind_group_layouts: Vec<BindGroupLayoutHandle>,
) -> ComputePipelineDescriptor {
    ComputePipelineDescriptor {
        label: None,
        bind_group_layouts,
        immediate_data_size: 0,
        shader: ShaderHandle::PLACEHOLDER,
        entry_point: ShaderEntryPointId::new(1, 1).expect("entry point is nonzero"),
        constants: Vec::new(),
    }
}

pub(super) fn render_pass_descriptor(
    color_attachments: Vec<Option<ColorAttachment>>,
    depth_stencil_attachment: Option<DepthStencilAttachment>,
) -> RenderPassDescriptor {
    RenderPassDescriptor {
        label: None,
        color_attachments,
        depth_stencil_attachment,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    }
}

pub(super) fn submission(operations: Vec<FrameOperation>) -> OrderedSubmission {
    OrderedSubmission {
        label: None,
        packets: vec![CommandPacket {
            label: None,
            operations,
        }],
    }
}

pub(super) fn render(
    descriptor: RenderPassDescriptor,
    commands: Vec<RenderCommand>,
) -> FrameOperation<'static> {
    FrameOperation::Render(RenderPassPacket {
        descriptor,
        commands,
    })
}

pub(super) fn compute(commands: Vec<ComputeCommand>) -> FrameOperation<'static> {
    FrameOperation::Compute(ComputePassPacket {
        label: None,
        timestamp_writes: None,
        commands,
    })
}

pub(super) fn transfer(commands: Vec<TransferCommand>) -> FrameOperation {
    FrameOperation::Transfer(TransferPacket {
        label: None,
        commands,
    })
}

fn slot<M>(index: usize) -> Handle<M> {
    Handle::from_parts(index as u32, 1).expect("generation is live")
}

fn lookup<M, T: Clone>(records: &[T], handle: Handle<M>, kind: ObjectKind) -> RhiResult<T> {
    records
        .get(handle.index() as usize)
        .filter(|_| handle.generation() == 1)
        .cloned()
        .ok_or(RhiError::InvalidHandle {
            kind,
            bits: handle.to_bits(),
        })
}

fn absent<M, T>(handle: Handle<M>, kind: ObjectKind) -> RhiResult<T> {
    Err(RhiError::InvalidHandle {
        kind,
        bits: handle.to_bits(),
    })
}
