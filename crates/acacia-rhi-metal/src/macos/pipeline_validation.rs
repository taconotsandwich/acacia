use acacia_rhi::{
    BindGroupLayoutDescriptor, BindingType, BlendFactor, BufferBindingType, GraphicsCapabilities,
    GraphicsFeatures, PrimitiveTopology, RenderPipelineDescriptor, RhiError, RhiResult,
    ShaderStages,
};

use crate::MetalEntryPointAbi;

use super::pipeline_mapping::{color_format_bytes, vertex_format_size};

pub(super) fn validate_pipeline_layouts(
    _object: &'static str,
    layouts: &[&BindGroupLayoutDescriptor],
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    validate_pipeline_layout_count(layouts.len(), capabilities)?;
    let mut dynamic_uniform = 0u32;
    let mut dynamic_storage = 0u32;
    for layout in layouts {
        for entry in &layout.entries {
            if let BindingType::Buffer {
                ty,
                has_dynamic_offset: true,
                ..
            } = entry.ty
            {
                match ty {
                    BufferBindingType::Uniform => dynamic_uniform += 1,
                    BufferBindingType::Storage { .. } => dynamic_storage += 1,
                }
            }
        }
    }
    if dynamic_uniform
        > capabilities
            .limits
            .max_dynamic_uniform_buffers_per_pipeline_layout
    {
        return Err(limit(
            "max_dynamic_uniform_buffers_per_pipeline_layout",
            u64::from(dynamic_uniform),
            u64::from(
                capabilities
                    .limits
                    .max_dynamic_uniform_buffers_per_pipeline_layout,
            ),
        ));
    }
    if dynamic_storage
        > capabilities
            .limits
            .max_dynamic_storage_buffers_per_pipeline_layout
    {
        return Err(limit(
            "max_dynamic_storage_buffers_per_pipeline_layout",
            u64::from(dynamic_storage),
            u64::from(
                capabilities
                    .limits
                    .max_dynamic_storage_buffers_per_pipeline_layout,
            ),
        ));
    }
    let non_sampler_bindings = layouts
        .iter()
        .flat_map(|layout| &layout.entries)
        .filter(|entry| !matches!(entry.ty, BindingType::Sampler(_)))
        .count();
    if non_sampler_bindings > capabilities.limits.max_non_sampler_bindings as usize {
        return Err(limit(
            "max_non_sampler_bindings",
            non_sampler_bindings as u64,
            u64::from(capabilities.limits.max_non_sampler_bindings),
        ));
    }
    validate_stage_binding_limits(layouts, capabilities)
}

pub(super) fn validate_pipeline_layout_count(
    count: usize,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if count > capabilities.limits.max_bind_groups as usize {
        return Err(limit(
            "max_bind_groups",
            count as u64,
            u64::from(capabilities.limits.max_bind_groups),
        ));
    }
    Ok(())
}

#[derive(Default)]
struct StageBindingCounts {
    sampled_textures: [u64; 3],
    samplers: [u64; 3],
    storage_buffers: [u64; 3],
    storage_textures: [u64; 3],
    uniform_buffers: [u64; 3],
    array_elements: [u64; 3],
    sampler_array_elements: [u64; 3],
}

fn validate_stage_binding_limits(
    layouts: &[&BindGroupLayoutDescriptor],
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    let mut counts = StageBindingCounts::default();
    for entry in layouts.iter().flat_map(|layout| &layout.entries) {
        if let Some(count) = entry.count {
            add_stages(
                &mut counts.array_elements,
                entry.visibility,
                u64::from(count),
            );
            if matches!(entry.ty, BindingType::Sampler(_)) {
                add_stages(
                    &mut counts.sampler_array_elements,
                    entry.visibility,
                    u64::from(count),
                );
            }
            continue;
        }
        let destination = match entry.ty {
            BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                ..
            } => &mut counts.uniform_buffers,
            BindingType::Buffer { .. } => &mut counts.storage_buffers,
            BindingType::Sampler(_) => &mut counts.samplers,
            BindingType::Texture { .. } => &mut counts.sampled_textures,
            BindingType::StorageTexture { .. } => &mut counts.storage_textures,
        };
        add_stages(destination, entry.visibility, 1);
    }
    let limits = &capabilities.limits;
    for (name, actual, supported) in [
        (
            "max_sampled_textures_per_shader_stage",
            stage_max(counts.sampled_textures),
            limits.max_sampled_textures_per_shader_stage,
        ),
        (
            "max_samplers_per_shader_stage",
            stage_max(counts.samplers),
            limits.max_samplers_per_shader_stage,
        ),
        (
            "max_storage_buffers_per_shader_stage",
            stage_max(counts.storage_buffers),
            limits.max_storage_buffers_per_shader_stage,
        ),
        (
            "max_storage_textures_per_shader_stage",
            stage_max(counts.storage_textures),
            limits.max_storage_textures_per_shader_stage,
        ),
        (
            "max_uniform_buffers_per_shader_stage",
            stage_max(counts.uniform_buffers),
            limits.max_uniform_buffers_per_shader_stage,
        ),
        (
            "max_binding_array_elements_per_shader_stage",
            stage_max(counts.array_elements),
            limits.max_binding_array_elements_per_shader_stage,
        ),
        (
            "max_binding_array_sampler_elements_per_shader_stage",
            stage_max(counts.sampler_array_elements),
            limits.max_binding_array_sampler_elements_per_shader_stage,
        ),
    ] {
        if actual > u64::from(supported) {
            return Err(limit(name, actual, u64::from(supported)));
        }
    }
    Ok(())
}

fn add_stages(destination: &mut [u64; 3], visibility: ShaderStages, count: u64) {
    for (index, stage) in [
        ShaderStages::VERTEX,
        ShaderStages::FRAGMENT,
        ShaderStages::COMPUTE,
    ]
    .into_iter()
    .enumerate()
    {
        if visibility.contains(stage) {
            destination[index] = destination[index].saturating_add(count);
        }
    }
}

fn stage_max(values: [u64; 3]) -> u64 {
    values.into_iter().max().unwrap_or(0)
}

pub(super) fn validate_render_pipeline(
    descriptor: &RenderPipelineDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    let limits = &capabilities.limits;
    if descriptor.vertex.buffers.len() > limits.max_vertex_buffers as usize {
        return Err(limit(
            "max_vertex_buffers",
            descriptor.vertex.buffers.len() as u64,
            u64::from(limits.max_vertex_buffers),
        ));
    }
    if descriptor.multisample.count == 0 {
        return Err(RhiError::InvalidDescriptor {
            object: "render pipeline",
            reason: "vertex-buffer count, sample count, or sample mask is unsupported".to_string(),
        });
    }
    if descriptor.multisample.mask != u64::MAX {
        return Err(RhiError::InvalidDescriptor {
            object: "render pipeline",
            reason: "vertex-buffer count, sample count, or sample mask is unsupported".to_string(),
        });
    }
    if descriptor.multisample.alpha_to_coverage_enabled && descriptor.multisample.count == 1 {
        return Err(RhiError::InvalidDescriptor {
            object: "render pipeline",
            reason: "vertex-buffer count, sample count, or sample mask is unsupported".to_string(),
        });
    }
    let attribute_count = descriptor
        .vertex
        .buffers
        .iter()
        .try_fold(0usize, |total, layout| {
            add_attribute_count(total, layout.attributes.len())
        })?;
    if attribute_count > limits.max_vertex_attributes as usize {
        return Err(limit(
            "max_vertex_attributes",
            attribute_count as u64,
            u64::from(limits.max_vertex_attributes),
        ));
    }
    for layout in &descriptor.vertex.buffers {
        if layout.array_stride > u64::from(limits.max_vertex_buffer_array_stride) {
            return Err(limit(
                "max_vertex_buffer_array_stride",
                layout.array_stride,
                u64::from(limits.max_vertex_buffer_array_stride),
            ));
        }
        for attribute in &layout.attributes {
            let size = u64::from(vertex_format_size(attribute.format));
            if attribute
                .offset
                .checked_add(size)
                .is_none_or(|end| end > layout.array_stride)
            {
                return Err(RhiError::InvalidDescriptor {
                    object: "render pipeline",
                    reason: "vertex attribute count, stride, or offset is invalid".to_string(),
                });
            }
        }
    }
    if descriptor
        .fragment
        .as_ref()
        .is_some_and(|fragment| fragment.targets.len() > limits.max_color_attachments as usize)
    {
        return Err(limit(
            "max_color_attachments",
            descriptor
                .fragment
                .as_ref()
                .map_or(0, |fragment| fragment.targets.len()) as u64,
            u64::from(limits.max_color_attachments),
        ));
    }
    let sample_feature = match descriptor.multisample.count {
        1 => None,
        2 => Some(acacia_rhi::TextureFormatFeatures::MULTISAMPLE_X2),
        4 => Some(acacia_rhi::TextureFormatFeatures::MULTISAMPLE_X4),
        8 => Some(acacia_rhi::TextureFormatFeatures::MULTISAMPLE_X8),
        16 => Some(acacia_rhi::TextureFormatFeatures::MULTISAMPLE_X16),
        _ => {
            return Err(RhiError::InvalidDescriptor {
                object: "render pipeline",
                reason: "sample count is unsupported".to_string(),
            });
        }
    };
    let mut attachment_bytes = 0;
    if let Some(fragment) = &descriptor.fragment {
        for target in fragment.targets.iter().flatten() {
            let format = capabilities
                .formats
                .iter()
                .find(|capability| capability.format == target.format)
                .ok_or_else(|| RhiError::InvalidDescriptor {
                    object: "render pipeline",
                    reason: "color target format is not advertised".to_string(),
                })?;
            if !format
                .allowed_usages
                .contains(acacia_rhi::TextureUsages::RENDER_ATTACHMENT)
                || sample_feature.is_some_and(|feature| !format.features.contains(feature))
                || target.blend.is_some()
                    && !format
                        .features
                        .contains(acacia_rhi::TextureFormatFeatures::BLENDABLE)
            {
                return Err(RhiError::InvalidDescriptor {
                    object: "render pipeline",
                    reason: "color target render, sample, or blend capability is unsupported"
                        .to_string(),
                });
            }
            validate_dual_source_blending(target.blend, capabilities.features)?;
            attachment_bytes = add_color_attachment_bytes(attachment_bytes, target.format)?;
        }
    }
    if attachment_bytes > limits.max_color_attachment_bytes_per_sample {
        return Err(limit(
            "max_color_attachment_bytes_per_sample",
            u64::from(attachment_bytes),
            u64::from(limits.max_color_attachment_bytes_per_sample),
        ));
    }
    if let Some(depth) = descriptor.depth_stencil {
        let format = capabilities
            .formats
            .iter()
            .find(|capability| capability.format == depth.format)
            .ok_or_else(|| RhiError::InvalidDescriptor {
                object: "render pipeline",
                reason: "depth-stencil format is not advertised".to_string(),
            })?;
        if !depth.format.is_depth_stencil()
            || !format
                .allowed_usages
                .contains(acacia_rhi::TextureUsages::RENDER_ATTACHMENT)
            || sample_feature.is_some_and(|feature| !format.features.contains(feature))
            || !depth.bias.slope_scale.is_finite()
            || !depth.bias.clamp.is_finite()
        {
            return Err(RhiError::InvalidDescriptor {
                object: "render pipeline",
                reason: "depth-stencil format, sample count, or bias is invalid".to_string(),
            });
        }
    }
    let strip = matches!(
        descriptor.primitive.topology,
        PrimitiveTopology::LineStrip | PrimitiveTopology::TriangleStrip
    );
    if !strip && descriptor.primitive.strip_index_format.is_some() {
        return Err(RhiError::InvalidDescriptor {
            object: "render pipeline",
            reason: "strip index format requires a strip topology".to_string(),
        });
    }
    for layout in &descriptor.vertex.buffers {
        if layout.array_stride == 0 || !layout.array_stride.is_multiple_of(4) {
            return Err(invalid(
                "render pipeline",
                "vertex buffer stride is zero, unaligned, or exceeds the device limit",
            ));
        }
        if layout.attributes.iter().any(|attribute| {
            let size = u64::from(vertex_format_size(attribute.format));
            !attribute.offset.is_multiple_of(size.min(4))
        }) {
            return Err(invalid(
                "render pipeline",
                "vertex attribute location, alignment, or extent is invalid",
            ));
        }
    }
    if strip && descriptor.primitive.strip_index_format.is_none() {
        return Err(invalid(
            "render pipeline",
            "strip index format must be present exactly for strip topologies",
        ));
    }
    if descriptor.primitive.unclipped_depth
        && !capabilities
            .features
            .contains(GraphicsFeatures::DEPTH_CLIP_CONTROL)
    {
        return Err(RhiError::RequiredFeatureMissing {
            feature: "DEPTH_CLIP_CONTROL",
        });
    }
    if descriptor
        .fragment
        .iter()
        .flat_map(|fragment| &fragment.targets)
        .flatten()
        .any(|target| target.format.is_depth_stencil())
    {
        return Err(invalid(
            "render pipeline",
            "color target format is not renderable as color",
        ));
    }
    Ok(())
}

pub(super) fn validate_compute_workgroup(
    workgroup_size: [u32; 3],
    workgroup_memory_size: u32,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    let invocations = workgroup_size
        .into_iter()
        .try_fold(1u32, u32::checked_mul)
        .ok_or_else(|| invalid("compute pipeline", "workgroup size product overflowed"))?;
    if invocations > capabilities.limits.max_compute_invocations_per_workgroup {
        return Err(limit(
            "max_compute_invocations_per_workgroup",
            u64::from(invocations),
            u64::from(capabilities.limits.max_compute_invocations_per_workgroup),
        ));
    }
    for (actual, supported) in workgroup_size
        .into_iter()
        .zip(capabilities.limits.max_compute_workgroup_size)
    {
        if actual > supported {
            return Err(limit(
                "max_compute_workgroup_size",
                u64::from(actual),
                u64::from(supported),
            ));
        }
    }
    if workgroup_memory_size > capabilities.limits.max_compute_workgroup_storage_size {
        return Err(limit(
            "max_compute_workgroup_storage_size",
            u64::from(workgroup_memory_size),
            u64::from(capabilities.limits.max_compute_workgroup_storage_size),
        ));
    }
    Ok(())
}

pub(super) fn validate_multiview(
    mask: Option<u32>,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    let Some(mask) = mask else {
        return Ok(());
    };
    if mask == 0 {
        return Err(invalid("render pipeline", "multiview mask is zero"));
    }
    if !capabilities.features.contains(GraphicsFeatures::MULTIVIEW) {
        return Err(RhiError::RequiredFeatureMissing {
            feature: "MULTIVIEW",
        });
    }
    let view_count = u32::BITS - mask.leading_zeros();
    if view_count > capabilities.limits.max_multiview_view_count {
        return Err(limit(
            "max_multiview_view_count",
            u64::from(view_count),
            u64::from(capabilities.limits.max_multiview_view_count),
        ));
    }
    let full_mask = if view_count == 32 {
        u32::MAX
    } else {
        (1u32 << view_count) - 1
    };
    if mask != full_mask {
        return Err(invalid(
            "render pipeline",
            "sparse multiview masks are not supported by the RHI feature contract",
        ));
    }
    Ok(())
}

pub(super) fn blend_uses_dual_source(blend: acacia_rhi::BlendState) -> bool {
    [
        blend.color.src_factor,
        blend.color.dst_factor,
        blend.alpha.src_factor,
        blend.alpha.dst_factor,
    ]
    .into_iter()
    .any(|factor| {
        matches!(
            factor,
            BlendFactor::Src1
                | BlendFactor::OneMinusSrc1
                | BlendFactor::Src1Alpha
                | BlendFactor::OneMinusSrc1Alpha
        )
    })
}

fn validate_dual_source_blending(
    blend: Option<acacia_rhi::BlendState>,
    features: GraphicsFeatures,
) -> RhiResult<()> {
    if blend.is_some_and(blend_uses_dual_source)
        && !features.contains(GraphicsFeatures::DUAL_SOURCE_BLENDING)
    {
        return Err(RhiError::RequiredFeatureMissing {
            feature: "DUAL_SOURCE_BLENDING",
        });
    }
    Ok(())
}

pub(super) fn validate_immediate_size(
    size: u32,
    capabilities: &GraphicsCapabilities,
    abi: &MetalEntryPointAbi,
) -> RhiResult<()> {
    if !size.is_multiple_of(4) || abi.immediate_data_size.unwrap_or(0) != size {
        return Err(RhiError::InvalidDescriptor {
            object: "pipeline",
            reason: format!(
                "pipeline immediate-data size {size} does not match entry point '{}' ABI {:?}",
                abi.entry_point, abi.immediate_data_size
            ),
        });
    }
    if size > capabilities.limits.max_immediate_data_size {
        return Err(limit(
            "max_immediate_data_size",
            u64::from(size),
            u64::from(capabilities.limits.max_immediate_data_size),
        ));
    }
    Ok(())
}

fn add_attribute_count(total: usize, additional: usize) -> RhiResult<usize> {
    total
        .checked_add(additional)
        .ok_or_else(|| invalid("render pipeline", "vertex attribute count overflows"))
}

fn add_color_attachment_bytes(total: u32, format: acacia_rhi::TextureFormat) -> RhiResult<u32> {
    total
        .checked_add(color_format_bytes(format))
        .ok_or_else(|| invalid("render pipeline", "color attachment byte cost overflows"))
}

fn limit(name: &'static str, required: u64, supported: u64) -> RhiError {
    RhiError::LimitExceeded {
        name,
        required,
        supported,
    }
}

fn invalid(object: &'static str, reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object,
        reason: reason.into(),
    }
}

#[cfg(test)]
#[path = "pipeline_validation_tests.rs"]
mod tests;
