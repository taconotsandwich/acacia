use std::sync::Arc;

use crate::{
    BindGroupHandle, BindGroupLayoutDescriptor, BindGroupLayoutHandle, BufferDescriptor,
    BufferHandle, ComputePipelineDescriptor, ComputePipelineHandle, Extent3d, QuerySetDescriptor,
    QuerySetHandle, RenderPipelineDescriptor, RenderPipelineHandle, RhiResult, SamplerDescriptor,
    SamplerHandle, TextureAspect, TextureDescriptor, TextureFormat, TextureHandle,
    TextureViewDescriptor, TextureViewDimension, TextureViewHandle,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureSubresourceRange {
    pub base_mip_level: u32,
    pub mip_level_count: u32,
    pub base_array_layer: u32,
    pub array_layer_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicBinding {
    pub binding: u32,
    pub base_offset: u64,
    pub binding_size: u64,
    pub buffer_size: u64,
    pub alignment: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundBufferSizes {
    pub binding: u32,
    pub sizes: Vec<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShaderBindingRequirement {
    pub group: u32,
    pub binding: u32,
    pub minimum_buffer_size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBuffer {
    pub descriptor: Arc<BufferDescriptor>,
    pub mapped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTexture {
    pub descriptor: Arc<TextureDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTextureView {
    pub texture: TextureHandle,
    pub descriptor: Arc<TextureViewDescriptor>,
    pub format: TextureFormat,
    pub dimension: TextureViewDimension,
    pub aspect: TextureAspect,
    pub range: TextureSubresourceRange,
    pub extent: Extent3d,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSampler {
    pub descriptor: Arc<SamplerDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBindGroupLayout {
    pub descriptor: Arc<BindGroupLayoutDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBindGroup {
    pub layout: BindGroupLayoutHandle,
    pub buffers: Vec<BufferHandle>,
    pub dynamic_bindings: Vec<DynamicBinding>,
    pub buffer_sizes: Vec<BoundBufferSizes>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedRenderPipeline {
    pub descriptor: Arc<RenderPipelineDescriptor>,
    pub binding_requirements: Arc<[ShaderBindingRequirement]>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedComputePipeline {
    pub descriptor: Arc<ComputePipelineDescriptor>,
    pub binding_requirements: Arc<[ShaderBindingRequirement]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedQuerySet {
    pub descriptor: Arc<QuerySetDescriptor>,
}

pub trait ValidationResolver: Send + Sync {
    fn resolve_buffer(&self, h: BufferHandle) -> RhiResult<ResolvedBuffer>;
    fn resolve_texture(&self, h: TextureHandle) -> RhiResult<ResolvedTexture>;
    fn resolve_texture_view(&self, h: TextureViewHandle) -> RhiResult<ResolvedTextureView>;
    fn resolve_sampler(&self, h: SamplerHandle) -> RhiResult<ResolvedSampler>;
    fn resolve_bind_group(&self, h: BindGroupHandle) -> RhiResult<ResolvedBindGroup>;
    fn resolve_bind_group_layout(
        &self,
        h: BindGroupLayoutHandle,
    ) -> RhiResult<ResolvedBindGroupLayout>;
    fn resolve_render_pipeline(&self, h: RenderPipelineHandle)
        -> RhiResult<ResolvedRenderPipeline>;
    fn resolve_compute_pipeline(
        &self,
        h: ComputePipelineHandle,
    ) -> RhiResult<ResolvedComputePipeline>;
    fn resolve_query_set(&self, h: QuerySetHandle) -> RhiResult<ResolvedQuerySet>;
}
