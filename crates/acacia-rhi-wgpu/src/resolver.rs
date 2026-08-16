use std::sync::Arc;

use acacia_rhi::{
    validation::{
        ResolvedBindGroup, ResolvedBindGroupLayout, ResolvedBuffer, ResolvedComputePipeline,
        ResolvedQuerySet, ResolvedRenderPipeline, ResolvedSampler, ResolvedTexture,
        ResolvedTextureView, TextureSubresourceRange, ValidationResolver,
    },
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BufferHandle, ComputePipelineHandle,
    Extent3d, QuerySetHandle, RenderPipelineHandle, RhiResult, SamplerHandle, SubmissionCatalog,
    TextureDescriptor, TextureDimension, TextureFormat, TextureHandle, TextureViewDescriptor,
    TextureViewDimension, TextureViewHandle,
};

use crate::device::WgpuDevice;

impl ValidationResolver for WgpuDevice {
    fn resolve_buffer(&self, handle: BufferHandle) -> RhiResult<ResolvedBuffer> {
        let buffer = self.buffers.lock().get_cloned(handle)?;
        let mapped = self.active_readbacks.lock().contains(&handle.to_bits());
        Ok(ResolvedBuffer {
            descriptor: buffer.descriptor,
            mapped,
        })
    }

    fn resolve_texture(&self, handle: TextureHandle) -> RhiResult<ResolvedTexture> {
        let texture = self.textures.lock().get_cloned(handle)?;
        Ok(ResolvedTexture {
            descriptor: texture.descriptor,
        })
    }

    fn resolve_texture_view(&self, handle: TextureViewHandle) -> RhiResult<ResolvedTextureView> {
        let view = self.texture_views.lock().get_cloned(handle)?;
        let texture_descriptor = self.textures.lock().get_cloned(view.texture)?.descriptor;
        Ok(project_texture_view(
            view.texture,
            view.descriptor,
            view.format,
            view.dimension,
            view.mip_level_count,
            view.array_layer_count,
            &texture_descriptor,
        ))
    }

    fn resolve_sampler(&self, handle: SamplerHandle) -> RhiResult<ResolvedSampler> {
        let sampler = self.samplers.lock().get_cloned(handle)?;
        Ok(ResolvedSampler {
            descriptor: sampler.descriptor,
        })
    }

    fn resolve_bind_group(&self, handle: BindGroupHandle) -> RhiResult<ResolvedBindGroup> {
        let bind_group = self.bind_groups.lock().get_cloned(handle)?;
        Ok(ResolvedBindGroup {
            layout: bind_group.layout,
            buffers: bind_group.buffers,
            dynamic_bindings: bind_group.dynamic_bindings,
            buffer_sizes: bind_group.buffer_sizes,
        })
    }

    fn resolve_bind_group_layout(
        &self,
        handle: BindGroupLayoutHandle,
    ) -> RhiResult<ResolvedBindGroupLayout> {
        let layout = self.bind_group_layouts.lock().get_cloned(handle)?;
        Ok(ResolvedBindGroupLayout {
            descriptor: layout.descriptor,
        })
    }

    fn resolve_render_pipeline(
        &self,
        handle: RenderPipelineHandle,
    ) -> RhiResult<ResolvedRenderPipeline> {
        let pipeline = self.render_pipelines.lock().get_cloned(handle)?;
        Ok(ResolvedRenderPipeline {
            descriptor: pipeline.descriptor,
            binding_requirements: pipeline.layout.binding_requirements,
        })
    }

    fn resolve_compute_pipeline(
        &self,
        handle: ComputePipelineHandle,
    ) -> RhiResult<ResolvedComputePipeline> {
        let pipeline = self.compute_pipelines.lock().get_cloned(handle)?;
        Ok(ResolvedComputePipeline {
            descriptor: pipeline.descriptor,
            binding_requirements: pipeline.layout.binding_requirements,
        })
    }

    fn resolve_query_set(&self, handle: QuerySetHandle) -> RhiResult<ResolvedQuerySet> {
        let query_set = self.query_sets.lock().get_cloned(handle)?;
        Ok(ResolvedQuerySet {
            descriptor: query_set.descriptor,
        })
    }
}

impl SubmissionCatalog for WgpuDevice {
    fn bind_group_entries(&self, handle: BindGroupHandle) -> RhiResult<Arc<[BindGroupEntry]>> {
        let bind_group = self.bind_groups.lock().get_cloned(handle)?;
        Ok(bind_group.entries)
    }
}

fn project_texture_view(
    texture: TextureHandle,
    descriptor: Arc<TextureViewDescriptor>,
    format: TextureFormat,
    dimension: TextureViewDimension,
    mip_level_count: u32,
    array_layer_count: u32,
    texture_descriptor: &TextureDescriptor,
) -> ResolvedTextureView {
    let base_mip_level = descriptor.base_mip_level;
    let extent = Extent3d {
        width: (texture_descriptor.size.width >> base_mip_level).max(1),
        height: (texture_descriptor.size.height >> base_mip_level).max(1),
        depth_or_array_layers: if texture_descriptor.dimension == TextureDimension::D3 {
            (texture_descriptor.size.depth_or_array_layers >> base_mip_level).max(1)
        } else {
            array_layer_count
        },
    };
    ResolvedTextureView {
        texture,
        aspect: descriptor.aspect,
        range: TextureSubresourceRange {
            base_mip_level,
            mip_level_count,
            base_array_layer: descriptor.base_array_layer,
            array_layer_count,
        },
        descriptor,
        format,
        dimension,
        extent,
    }
}

#[cfg(test)]
mod tests {
    use acacia_rhi::{MemoryIntent, TextureAspect, TextureUsages};

    use super::*;

    #[test]
    fn native_texture_view_metadata_projects_to_neutral_record() {
        let descriptor = Arc::new(TextureViewDescriptor {
            label: Some("array view".to_string()),
            format: None,
            dimension: Some(TextureViewDimension::D2Array),
            aspect: TextureAspect::All,
            base_mip_level: 2,
            mip_level_count: Some(3),
            base_array_layer: 4,
            array_layer_count: Some(5),
        });
        let texture_descriptor = TextureDescriptor {
            label: Some("texture".to_string()),
            size: Extent3d {
                width: 64,
                height: 32,
                depth_or_array_layers: 12,
            },
            mip_level_count: 6,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING,
            memory: MemoryIntent::GpuOnly,
            view_formats: Vec::new(),
        };

        let resolved = project_texture_view(
            TextureHandle::PLACEHOLDER,
            descriptor.clone(),
            TextureFormat::Rgba8Unorm,
            TextureViewDimension::D2Array,
            3,
            5,
            &texture_descriptor,
        );

        assert!(Arc::ptr_eq(&resolved.descriptor, &descriptor));
        assert_eq!(resolved.texture, TextureHandle::PLACEHOLDER);
        assert_eq!(resolved.format, TextureFormat::Rgba8Unorm);
        assert_eq!(resolved.dimension, TextureViewDimension::D2Array);
        assert_eq!(resolved.aspect, TextureAspect::All);
        assert_eq!(
            resolved.range,
            TextureSubresourceRange {
                base_mip_level: 2,
                mip_level_count: 3,
                base_array_layer: 4,
                array_layer_count: 5,
            }
        );
        assert_eq!(
            resolved.extent,
            Extent3d {
                width: 16,
                height: 8,
                depth_or_array_layers: 5,
            }
        );
    }
}
