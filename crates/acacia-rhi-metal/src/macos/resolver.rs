use std::{collections::BTreeMap, sync::Arc};

use acacia_rhi::{
    validation::{
        ResolvedBindGroup, ResolvedBindGroupLayout, ResolvedBuffer, ResolvedComputePipeline,
        ResolvedQuerySet, ResolvedRenderPipeline, ResolvedSampler, ResolvedTexture,
        ResolvedTextureView, ShaderBindingRequirement, TextureSubresourceRange, ValidationResolver,
    },
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BufferHandle, ComputePipelineHandle,
    QuerySetHandle, RenderPipelineHandle, RhiError, RhiResult, SamplerHandle, ShaderAbiEntry,
    SubmissionCatalog, TextureHandle, TextureViewHandle,
};

use crate::MetalEntryPointExtension;

use super::{
    device::MetalDevice,
    resources::{NativeBindGroup, NativeTextureView},
};

pub(super) fn pipeline_binding_requirements(
    entries: &[&ShaderAbiEntry<MetalEntryPointExtension>],
) -> RhiResult<Arc<[ShaderBindingRequirement]>> {
    let mut merged = BTreeMap::new();
    for entry in entries {
        for binding in &entry.extension.bindings {
            let minimum_buffer_size = entry
                .extension
                .buffer_binding_requirements
                .binary_search_by_key(&(binding.group, binding.binding), |requirement| {
                    (requirement.group, requirement.binding)
                })
                .ok()
                .map(|index| entry.extension.buffer_binding_requirements[index].minimum_size);
            let key = (binding.group, binding.binding);
            if merged
                .insert(key, minimum_buffer_size)
                .is_some_and(|previous| previous != minimum_buffer_size)
            {
                return Err(RhiError::ShaderRejected {
                    reason: format!(
                        "Metal shader stages disagree about binding {}:{}",
                        binding.group, binding.binding
                    ),
                });
            }
        }
    }
    Ok(merged
        .into_iter()
        .map(
            |((group, binding), minimum_buffer_size)| ShaderBindingRequirement {
                group,
                binding,
                minimum_buffer_size,
            },
        )
        .collect::<Vec<_>>()
        .into())
}

fn resolved_bind_group(native: &NativeBindGroup) -> ResolvedBindGroup {
    ResolvedBindGroup {
        layout: native.layout,
        buffers: native.buffers.clone(),
        dynamic_bindings: native.dynamic_bindings.clone(),
        buffer_sizes: native.buffer_sizes.clone(),
    }
}

fn resolved_texture_view(native: &NativeTextureView) -> ResolvedTextureView {
    let base_mip_level = native.base_mip_level;
    ResolvedTextureView {
        texture: native.texture,
        descriptor: Arc::clone(&native.descriptor),
        format: native.format,
        dimension: native.dimension,
        aspect: native.aspect,
        range: TextureSubresourceRange {
            base_mip_level,
            mip_level_count: native.mip_level_count,
            base_array_layer: native.base_array_layer,
            array_layer_count: native.array_layer_count,
        },
        extent: native.extent(),
    }
}

impl ValidationResolver for MetalDevice {
    fn resolve_buffer(&self, h: BufferHandle) -> RhiResult<ResolvedBuffer> {
        let native = self.buffers.lock().get(h)?.clone();
        Ok(ResolvedBuffer {
            descriptor: native.descriptor,
            mapped: false,
        })
    }

    fn resolve_texture(&self, h: TextureHandle) -> RhiResult<ResolvedTexture> {
        let native = self.textures.lock().get(h)?.clone();
        Ok(ResolvedTexture {
            descriptor: native.descriptor,
        })
    }

    fn resolve_texture_view(&self, h: TextureViewHandle) -> RhiResult<ResolvedTextureView> {
        let native = self.texture_views.lock().get(h)?.clone();
        Ok(resolved_texture_view(&native))
    }

    fn resolve_sampler(&self, h: SamplerHandle) -> RhiResult<ResolvedSampler> {
        let native = self.samplers.lock().get(h)?.clone();
        Ok(ResolvedSampler {
            descriptor: native.descriptor,
        })
    }

    fn resolve_bind_group(&self, h: BindGroupHandle) -> RhiResult<ResolvedBindGroup> {
        let native = self.bind_groups.lock().get(h)?.clone();
        Ok(resolved_bind_group(&native))
    }

    fn resolve_bind_group_layout(
        &self,
        h: BindGroupLayoutHandle,
    ) -> RhiResult<ResolvedBindGroupLayout> {
        let native = self.bind_group_layouts.lock().get(h)?.clone();
        Ok(ResolvedBindGroupLayout {
            descriptor: native.descriptor,
        })
    }

    fn resolve_render_pipeline(
        &self,
        h: RenderPipelineHandle,
    ) -> RhiResult<ResolvedRenderPipeline> {
        let native = self.render_pipelines.lock().get(h)?.clone();
        Ok(ResolvedRenderPipeline {
            descriptor: native.descriptor,
            binding_requirements: native.binding_requirements,
        })
    }

    fn resolve_compute_pipeline(
        &self,
        h: ComputePipelineHandle,
    ) -> RhiResult<ResolvedComputePipeline> {
        let native = self.compute_pipelines.lock().get(h)?.clone();
        Ok(ResolvedComputePipeline {
            descriptor: native.descriptor,
            binding_requirements: native.binding_requirements,
        })
    }

    fn resolve_query_set(&self, h: QuerySetHandle) -> RhiResult<ResolvedQuerySet> {
        let native = self.query_sets.lock().get(h)?.clone();
        Ok(ResolvedQuerySet {
            descriptor: native.descriptor,
        })
    }
}

impl SubmissionCatalog for MetalDevice {
    fn bind_group_entries(&self, h: BindGroupHandle) -> RhiResult<Arc<[BindGroupEntry]>> {
        let native = self.bind_groups.lock().get(h)?.clone();
        Ok(native.entries)
    }
}

#[cfg(test)]
mod tests {
    use acacia_rhi::validation::{BoundBufferSizes, DynamicBinding};

    use super::*;
    use crate::macos::resources::{NativeBindGroup, NativeBinding};

    #[test]
    fn native_bind_group_projects_logical_buffer_facts() {
        let layout = BindGroupLayoutHandle::from_parts(2, 3).unwrap();
        let buffer = BufferHandle::from_parts(5, 7).unwrap();
        let native = NativeBindGroup {
            layout,
            native_entries: Arc::from(Vec::<NativeBinding>::new()),
            entries: Arc::from(Vec::<BindGroupEntry>::new()),
            buffers: vec![buffer],
            dynamic_bindings: vec![DynamicBinding {
                binding: 4,
                base_offset: 16,
                binding_size: 64,
                buffer_size: 256,
                alignment: 16,
            }],
            buffer_sizes: vec![BoundBufferSizes {
                binding: 4,
                sizes: vec![64],
            }],
        };

        let resolved = resolved_bind_group(&native);
        assert_eq!(resolved.layout, layout);
        assert_eq!(resolved.buffers, [buffer]);
        assert_eq!(resolved.dynamic_bindings, native.dynamic_bindings);
        assert_eq!(resolved.buffer_sizes, native.buffer_sizes);
    }
}
