use std::collections::BTreeSet;

use acacia_rhi::{
    BindGroupLayoutDescriptor, BindingType, BufferBindingType, GraphicsCapabilities,
    GraphicsFeatures, PrimitiveTopology, RenderPipelineDescriptor, RhiError, RhiResult,
    ShaderStages, TextureFormat, TextureFormatFeatures, TextureUsages,
};

use crate::formats::texture_format;

pub(crate) fn validate_pipeline_layouts(
    _object: &'static str,
    layouts: &[&BindGroupLayoutDescriptor],
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if layouts.len() > capabilities.limits.max_bind_groups as usize {
        return Err(limit(
            "max_bind_groups",
            layouts.len() as u64,
            u64::from(capabilities.limits.max_bind_groups),
        ));
    }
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
    validate_stage_binding_limits(layouts, capabilities)?;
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

pub(crate) fn validate_render_pipeline(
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
    let mut locations = BTreeSet::new();
    let mut attribute_count = 0usize;
    for buffer in &descriptor.vertex.buffers {
        if buffer.array_stride == 0 {
            return Err(invalid(
                "render pipeline",
                "vertex buffer stride is zero, unaligned, or exceeds the device limit",
            ));
        }
        if buffer.array_stride > u64::from(limits.max_vertex_buffer_array_stride) {
            return Err(limit(
                "max_vertex_buffer_array_stride",
                buffer.array_stride,
                u64::from(limits.max_vertex_buffer_array_stride),
            ));
        }
        if !buffer.array_stride.is_multiple_of(4) {
            return Err(invalid(
                "render pipeline",
                "vertex buffer stride is zero, unaligned, or exceeds the device limit",
            ));
        }
        attribute_count = attribute_count
            .checked_add(buffer.attributes.len())
            .ok_or_else(|| invalid("render pipeline", "vertex attribute count overflows"))?;
        for attribute in &buffer.attributes {
            let native = vertex_format(attribute.format);
            if !locations.insert(attribute.shader_location)
                || !attribute.offset.is_multiple_of(native.size().min(4))
                || attribute
                    .offset
                    .checked_add(native.size())
                    .is_none_or(|end| end > buffer.array_stride)
            {
                return Err(invalid(
                    "render pipeline",
                    "vertex attribute location, alignment, or extent is invalid",
                ));
            }
        }
    }
    if attribute_count > limits.max_vertex_attributes as usize {
        return Err(limit(
            "max_vertex_attributes",
            attribute_count as u64,
            u64::from(limits.max_vertex_attributes),
        ));
    }
    let strip = matches!(
        descriptor.primitive.topology,
        PrimitiveTopology::LineStrip | PrimitiveTopology::TriangleStrip
    );
    if descriptor.primitive.strip_index_format.is_some() != strip {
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
    validate_multisample(descriptor, capabilities)?;
    validate_targets(descriptor, capabilities)?;
    validate_multiview(descriptor.multiview_mask, capabilities)?;
    Ok(())
}

pub(crate) fn validate_compute_workgroup(
    workgroup_size: [u32; 3],
    workgroup_memory_size: u32,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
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
    let invocations = workgroup_size
        .into_iter()
        .try_fold(1u32, u32::checked_mul)
        .ok_or_else(|| invalid("compute pipeline", "shader workgroup size overflows"))?;
    if invocations > capabilities.limits.max_compute_invocations_per_workgroup {
        return Err(limit(
            "max_compute_invocations_per_workgroup",
            u64::from(invocations),
            u64::from(capabilities.limits.max_compute_invocations_per_workgroup),
        ));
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

fn validate_targets(
    descriptor: &RenderPipelineDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    let targets = descriptor
        .fragment
        .as_ref()
        .map_or(&[][..], |fragment| fragment.targets.as_slice());
    if targets.len() > capabilities.limits.max_color_attachments as usize {
        return Err(limit(
            "max_color_attachments",
            targets.len() as u64,
            u64::from(capabilities.limits.max_color_attachments),
        ));
    }
    let mut bytes_per_sample = 0u32;
    for target in targets.iter().flatten() {
        let format = format_capabilities(target.format, capabilities)?;
        let native = texture_format(target.format);
        if native.is_depth_stencil_format()
            || !format
                .allowed_usages
                .contains(TextureUsages::RENDER_ATTACHMENT)
        {
            return Err(invalid(
                "render pipeline",
                "color target format is not renderable as color",
            ));
        }
        if target.blend.is_some() && !format.features.contains(TextureFormatFeatures::BLENDABLE) {
            return Err(invalid(
                "render pipeline",
                "color target format is not blendable",
            ));
        }
        if target.blend.is_some_and(uses_dual_source)
            && !capabilities
                .features
                .contains(GraphicsFeatures::DUAL_SOURCE_BLENDING)
        {
            return Err(RhiError::RequiredFeatureMissing {
                feature: "DUAL_SOURCE_BLENDING",
            });
        }
        bytes_per_sample = bytes_per_sample
            .checked_add(native.block_copy_size(None).unwrap_or(0))
            .ok_or_else(|| invalid("render pipeline", "color attachment byte cost overflows"))?;
    }
    if bytes_per_sample > capabilities.limits.max_color_attachment_bytes_per_sample {
        return Err(limit(
            "max_color_attachment_bytes_per_sample",
            u64::from(bytes_per_sample),
            u64::from(capabilities.limits.max_color_attachment_bytes_per_sample),
        ));
    }
    if let Some(depth) = descriptor.depth_stencil {
        let format = format_capabilities(depth.format, capabilities)?;
        if !texture_format(depth.format).is_depth_stencil_format()
            || !format
                .allowed_usages
                .contains(TextureUsages::RENDER_ATTACHMENT)
            || !depth.bias.slope_scale.is_finite()
            || !depth.bias.clamp.is_finite()
        {
            return Err(invalid(
                "render pipeline",
                "depth/stencil format or depth bias is invalid",
            ));
        }
    }
    Ok(())
}

fn validate_multisample(
    descriptor: &RenderPipelineDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if descriptor.multisample.mask != u64::MAX {
        return Err(invalid(
            "render pipeline",
            "sample mask must select every sample",
        ));
    }
    let sample_feature = match descriptor.multisample.count {
        1 => None,
        2 => Some(TextureFormatFeatures::MULTISAMPLE_X2),
        4 => Some(TextureFormatFeatures::MULTISAMPLE_X4),
        8 => Some(TextureFormatFeatures::MULTISAMPLE_X8),
        16 => Some(TextureFormatFeatures::MULTISAMPLE_X16),
        _ => return Err(invalid("render pipeline", "sample count is unsupported")),
    };
    if descriptor.multisample.alpha_to_coverage_enabled && sample_feature.is_none() {
        return Err(invalid(
            "render pipeline",
            "alpha-to-coverage requires multisampling",
        ));
    }
    if let Some(feature) = sample_feature {
        let target_formats = descriptor
            .fragment
            .iter()
            .flat_map(|fragment| &fragment.targets)
            .flatten()
            .map(|target| target.format)
            .chain(descriptor.depth_stencil.map(|depth| depth.format));
        for format in target_formats {
            if !format_capabilities(format, capabilities)?
                .features
                .contains(feature)
            {
                return Err(invalid(
                    "render pipeline",
                    "attachment format does not support the pipeline sample count",
                ));
            }
        }
    }
    Ok(())
}

fn validate_multiview(mask: Option<u32>, capabilities: &GraphicsCapabilities) -> RhiResult<()> {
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

fn uses_dual_source(blend: acacia_rhi::BlendState) -> bool {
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
            acacia_rhi::BlendFactor::Src1
                | acacia_rhi::BlendFactor::OneMinusSrc1
                | acacia_rhi::BlendFactor::Src1Alpha
                | acacia_rhi::BlendFactor::OneMinusSrc1Alpha
        )
    })
}

fn format_capabilities(
    format: TextureFormat,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<&acacia_rhi::TextureFormatCapabilities> {
    capabilities
        .formats
        .iter()
        .find(|candidate| candidate.format == format)
        .ok_or_else(|| invalid("render pipeline", "attachment format is unavailable"))
}

fn vertex_format(value: acacia_rhi::VertexFormat) -> wgpu::VertexFormat {
    crate::pipelines::vertex_format(value)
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
