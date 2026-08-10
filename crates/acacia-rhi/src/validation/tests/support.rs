use std::sync::Arc;

use crate::{
    BindGroupHandle, BufferDescriptor, BufferHandle, BufferUsages, ComputePipelineHandle, Extent3d,
    Handle, MemoryIntent, ObjectKind, QuerySetDescriptor, QuerySetHandle, QueryType,
    RenderPipelineHandle, RhiError, RhiResult, SamplerHandle, TextureDescriptor, TextureDimension,
    TextureFormat, TextureHandle, TextureUsages, TextureViewHandle,
};

use super::resolver::{
    ResolvedBindGroup, ResolvedBindGroupLayout, ResolvedBuffer, ResolvedComputePipeline,
    ResolvedQuerySet, ResolvedRenderPipeline, ResolvedSampler, ResolvedTexture,
    ResolvedTextureView, ValidationResolver,
};

/// A resolver holding many records, so a test can build the exact set of
/// buffers, textures and query sets a command walk needs.
///
/// Handles are slot indices into the matching vector with generation 1; any
/// other handle resolves to `InvalidHandle`, the same way a real arena behaves.
#[derive(Default)]
pub(crate) struct TestResolver {
    buffers: Vec<ResolvedBuffer>,
    textures: Vec<ResolvedTexture>,
    texture_views: Vec<ResolvedTextureView>,
    query_sets: Vec<ResolvedQuerySet>,
}

impl TestResolver {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn add_buffer(&mut self, size: u64, usage: BufferUsages) -> BufferHandle {
        self.push_buffer(size, usage, false)
    }

    pub(crate) fn add_mapped_buffer(&mut self, size: u64, usage: BufferUsages) -> BufferHandle {
        self.push_buffer(size, usage, true)
    }

    fn push_buffer(&mut self, size: u64, usage: BufferUsages, mapped: bool) -> BufferHandle {
        self.buffers.push(ResolvedBuffer {
            descriptor: Arc::new(BufferDescriptor {
                label: Some("test buffer".into()),
                size,
                usage,
                memory: MemoryIntent::GpuOnly,
            }),
            mapped,
        });
        slot(self.buffers.len() - 1)
    }

    pub(crate) fn add_texture(&mut self, descriptor: TextureDescriptor) -> TextureHandle {
        self.textures.push(ResolvedTexture {
            descriptor: Arc::new(descriptor),
        });
        slot(self.textures.len() - 1)
    }

    pub(crate) fn add_texture_view(&mut self, view: ResolvedTextureView) -> TextureViewHandle {
        self.texture_views.push(view);
        slot(self.texture_views.len() - 1)
    }

    pub(crate) fn add_query_set(&mut self, ty: QueryType, count: u32) -> QuerySetHandle {
        self.query_sets.push(ResolvedQuerySet {
            descriptor: Arc::new(QuerySetDescriptor {
                label: Some("test query set".into()),
                ty,
                count,
            }),
        });
        slot(self.query_sets.len() - 1)
    }
}

/// A 2D `Rgba8Unorm` texture with both copy usages, the ordinary subject of a
/// transfer test.
pub(crate) fn copyable_texture(width: u32, height: u32, layers: u32) -> TextureDescriptor {
    TextureDescriptor {
        label: Some("test texture".into()),
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
        memory: MemoryIntent::GpuOnly,
        view_formats: Vec::new(),
    }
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

impl ValidationResolver for TestResolver {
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
        absent(h, ObjectKind::BindGroup)
    }

    fn resolve_bind_group_layout(
        &self,
        h: crate::BindGroupLayoutHandle,
    ) -> RhiResult<ResolvedBindGroupLayout> {
        absent(h, ObjectKind::BindGroupLayout)
    }

    fn resolve_render_pipeline(
        &self,
        h: RenderPipelineHandle,
    ) -> RhiResult<ResolvedRenderPipeline> {
        absent(h, ObjectKind::RenderPipeline)
    }

    fn resolve_compute_pipeline(
        &self,
        h: ComputePipelineHandle,
    ) -> RhiResult<ResolvedComputePipeline> {
        absent(h, ObjectKind::ComputePipeline)
    }

    fn resolve_query_set(&self, h: QuerySetHandle) -> RhiResult<ResolvedQuerySet> {
        lookup(&self.query_sets, h, ObjectKind::QuerySet)
    }
}
