use std::sync::Arc;

use acacia_rhi::{
    validation::{
        ResolvedBindGroup, ResolvedBindGroupLayout, ResolvedBuffer, ResolvedComputePipeline,
        ResolvedQuerySet, ResolvedRenderPipeline, ResolvedSampler, ResolvedTexture,
        ResolvedTextureView, TextureSubresourceRange, ValidationResolver,
    },
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BufferHandle, ComputePipelineHandle,
    Extent3d, QuerySetHandle, RenderPipelineHandle, RhiError, RhiResult, SamplerHandle,
    SubmissionCatalog, TextureDimension, TextureHandle, TextureViewHandle,
};

use super::device::{lock, VulkanDevice};

impl ValidationResolver for VulkanDevice {
    fn resolve_buffer(&self, handle: BufferHandle) -> RhiResult<ResolvedBuffer> {
        let descriptor = Arc::clone(&lock(&self.buffers).get(handle)?.descriptor);
        Ok(ResolvedBuffer {
            descriptor,
            mapped: false,
        })
    }

    fn resolve_texture(&self, handle: TextureHandle) -> RhiResult<ResolvedTexture> {
        let descriptor = Arc::clone(&lock(&self.textures).get(handle)?.descriptor);
        Ok(ResolvedTexture { descriptor })
    }

    fn resolve_texture_view(&self, handle: TextureViewHandle) -> RhiResult<ResolvedTextureView> {
        let views = lock(&self.texture_views);
        let view = views.get(handle)?;
        let texture = &view.texture_descriptor;
        let base_mip_level = view.base_mip_level;
        Ok(ResolvedTextureView {
            texture: view.texture,
            descriptor: Arc::clone(&view.descriptor),
            format: view.format,
            dimension: view.dimension,
            aspect: view.aspect,
            range: TextureSubresourceRange {
                base_mip_level,
                mip_level_count: view.mip_level_count,
                base_array_layer: view.base_array_layer,
                array_layer_count: view.array_layer_count,
            },
            extent: Extent3d {
                width: (texture.size.width >> base_mip_level).max(1),
                height: (texture.size.height >> base_mip_level).max(1),
                depth_or_array_layers: if texture.dimension == TextureDimension::D3 {
                    (texture.size.depth_or_array_layers >> base_mip_level).max(1)
                } else {
                    view.array_layer_count
                },
            },
        })
    }

    fn resolve_sampler(&self, handle: SamplerHandle) -> RhiResult<ResolvedSampler> {
        let descriptor = Arc::clone(&lock(&self.samplers).get(handle)?.descriptor);
        Ok(ResolvedSampler { descriptor })
    }

    fn resolve_bind_group(&self, handle: BindGroupHandle) -> RhiResult<ResolvedBindGroup> {
        let groups = lock(&self.bind_groups);
        let group = groups.get(handle)?;
        Ok(ResolvedBindGroup {
            layout: group.layout,
            buffers: group.buffers.clone(),
            dynamic_bindings: group.dynamic_bindings.clone(),
            buffer_sizes: group.buffer_sizes.clone(),
        })
    }

    fn resolve_bind_group_layout(
        &self,
        handle: BindGroupLayoutHandle,
    ) -> RhiResult<ResolvedBindGroupLayout> {
        let descriptor = Arc::clone(&lock(&self.bind_group_layouts).get(handle)?.descriptor);
        Ok(ResolvedBindGroupLayout { descriptor })
    }

    fn resolve_render_pipeline(
        &self,
        handle: RenderPipelineHandle,
    ) -> RhiResult<ResolvedRenderPipeline> {
        let pipelines = lock(&self.render_pipelines);
        let pipeline = pipelines.get(handle)?;
        Ok(ResolvedRenderPipeline {
            descriptor: Arc::clone(&pipeline.descriptor),
            binding_requirements: Arc::clone(&pipeline.layout.binding_requirements),
        })
    }

    fn resolve_compute_pipeline(
        &self,
        handle: ComputePipelineHandle,
    ) -> RhiResult<ResolvedComputePipeline> {
        let pipelines = lock(&self.compute_pipelines);
        let pipeline = pipelines.get(handle)?;
        Ok(ResolvedComputePipeline {
            descriptor: Arc::clone(&pipeline.descriptor),
            binding_requirements: Arc::clone(&pipeline.layout.binding_requirements),
        })
    }

    fn resolve_query_set(&self, _handle: QuerySetHandle) -> RhiResult<ResolvedQuerySet> {
        Err(RhiError::Unsupported {
            operation: "resolving Vulkan query sets before query set support",
        })
    }
}

impl SubmissionCatalog for VulkanDevice {
    fn bind_group_entries(&self, handle: BindGroupHandle) -> RhiResult<Arc<[BindGroupEntry]>> {
        Ok(Arc::clone(&lock(&self.bind_groups).get(handle)?.entries))
    }
}
