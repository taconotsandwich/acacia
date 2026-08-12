use std::collections::BTreeSet;

use crate::{
    BlendState, DepthBiasState, DepthStencilState, GraphicsCapabilities, GraphicsFeatures,
    PrimitiveTopology, RenderPipelineDescriptor, RhiError, RhiResult, StencilOperation,
    StencilState, TextureFormat, TextureFormatFeatures, TextureUsages,
};

use super::super::common::{invalid_descriptor, limit};

pub fn validate_render_pipeline(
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
            return Err(invalid_descriptor(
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
            return Err(invalid_descriptor(
                "render pipeline",
                "vertex buffer stride is zero, unaligned, or exceeds the device limit",
            ));
        }
        attribute_count = add_attribute_count(attribute_count, buffer.attributes.len())?;
        for attribute in &buffer.attributes {
            if !locations.insert(attribute.shader_location)
                || !attribute
                    .offset
                    .is_multiple_of(attribute.format.alignment())
                || attribute
                    .offset
                    .checked_add(attribute.format.size())
                    .is_none_or(|end| end > buffer.array_stride)
            {
                return Err(invalid_descriptor(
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
        return Err(invalid_descriptor(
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

pub fn validate_multiview(mask: Option<u32>, capabilities: &GraphicsCapabilities) -> RhiResult<()> {
    let Some(mask) = mask else {
        return Ok(());
    };
    if mask == 0 {
        return Err(invalid_descriptor(
            "render pipeline",
            "multiview mask is zero",
        ));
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
        return Err(invalid_descriptor(
            "render pipeline",
            "sparse multiview masks are not supported by the RHI feature contract",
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
    if descriptor.depth_stencil.is_none() && !targets.iter().any(Option::is_some) {
        return Err(invalid_descriptor(
            "render pipeline",
            "render pipeline has no color or depth/stencil attachment",
        ));
    }
    let mut bytes_per_sample = 0u32;
    for target in targets.iter().flatten() {
        let format = format_capabilities(target.format, capabilities)?;
        if target.format.is_depth_stencil()
            || !format
                .allowed_usages
                .contains(TextureUsages::RENDER_ATTACHMENT)
        {
            return Err(invalid_descriptor(
                "render pipeline",
                "color target format is not renderable as color",
            ));
        }
        if target.blend.is_some() && !format.features.contains(TextureFormatFeatures::BLENDABLE) {
            return Err(invalid_descriptor(
                "render pipeline",
                "color target format is not blendable",
            ));
        }
        validate_dual_source_blending(target.blend, capabilities.features)?;
        bytes_per_sample = add_color_attachment_bytes(bytes_per_sample, target.format)?;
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
        if depth_enabled(depth) && !depth.format.has_depth_aspect() {
            return Err(invalid_descriptor(
                "render pipeline",
                "enabled depth state requires a format with a depth aspect",
            ));
        }
        if depth.format.has_depth_aspect() && depth.depth_write_enabled.is_none() {
            return Err(invalid_descriptor(
                "render pipeline",
                "depth format requires depth_write_enabled",
            ));
        }
        let depth_compare_required = depth.depth_write_enabled == Some(true)
            || depth.stencil.front.depth_fail_op != StencilOperation::Keep
            || depth.stencil.back.depth_fail_op != StencilOperation::Keep;
        if depth.format.has_depth_aspect()
            && depth_compare_required
            && depth.depth_compare.is_none()
        {
            return Err(invalid_descriptor(
                "render pipeline",
                "depth writes and stencil depth-fail operations require depth_compare",
            ));
        }
        if stencil_enabled(depth.stencil) && !depth.format.has_stencil_aspect() {
            return Err(invalid_descriptor(
                "render pipeline",
                "enabled stencil state requires a format with a stencil aspect",
            ));
        }
        if !depth.format.is_depth_stencil()
            || !format
                .allowed_usages
                .contains(TextureUsages::RENDER_ATTACHMENT)
            || !depth.bias.slope_scale.is_finite()
            || !depth.bias.clamp.is_finite()
        {
            return Err(invalid_descriptor(
                "render pipeline",
                "depth/stencil format or depth bias is invalid",
            ));
        }
        if depth_bias_enabled(depth.bias)
            && !matches!(
                descriptor.primitive.topology,
                PrimitiveTopology::TriangleList | PrimitiveTopology::TriangleStrip
            )
        {
            return Err(invalid_descriptor(
                "render pipeline",
                "depth bias requires a triangle topology",
            ));
        }
    }
    Ok(())
}

fn depth_enabled(state: DepthStencilState) -> bool {
    state.depth_write_enabled.unwrap_or(false)
        || state
            .depth_compare
            .is_some_and(|compare| compare != crate::CompareFunction::Always)
}

fn stencil_enabled(state: StencilState) -> bool {
    (state.front != crate::StencilFaceState::default()
        || state.back != crate::StencilFaceState::default())
        && (state.read_mask != 0 || state.write_mask != 0)
}

fn depth_bias_enabled(state: DepthBiasState) -> bool {
    state.constant != 0 || state.slope_scale != 0.0 || state.clamp != 0.0
}

fn validate_multisample(
    descriptor: &RenderPipelineDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if descriptor.multisample.mask != u64::MAX {
        return Err(invalid_descriptor(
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
        _ => {
            return Err(invalid_descriptor(
                "render pipeline",
                "sample count is unsupported",
            ));
        }
    };
    if descriptor.multisample.alpha_to_coverage_enabled && sample_feature.is_none() {
        return Err(invalid_descriptor(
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
                return Err(invalid_descriptor(
                    "render pipeline",
                    "attachment format does not support the pipeline sample count",
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn add_attribute_count(total: usize, additional: usize) -> RhiResult<usize> {
    total
        .checked_add(additional)
        .ok_or_else(|| invalid_descriptor("render pipeline", "vertex attribute count overflows"))
}

pub(crate) fn add_color_attachment_bytes(total: u32, format: TextureFormat) -> RhiResult<u32> {
    total
        .checked_add(format.color_attachment_bytes_per_sample().unwrap_or(0))
        .ok_or_else(|| {
            invalid_descriptor("render pipeline", "color attachment byte cost overflows")
        })
}

pub(crate) fn validate_dual_source_blending(
    blend: Option<BlendState>,
    features: GraphicsFeatures,
) -> RhiResult<()> {
    if blend.is_some_and(uses_dual_source)
        && !features.contains(GraphicsFeatures::DUAL_SOURCE_BLENDING)
    {
        return Err(RhiError::RequiredFeatureMissing {
            feature: "DUAL_SOURCE_BLENDING",
        });
    }
    Ok(())
}

fn uses_dual_source(blend: BlendState) -> bool {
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
            crate::BlendFactor::Src1
                | crate::BlendFactor::OneMinusSrc1
                | crate::BlendFactor::Src1Alpha
                | crate::BlendFactor::OneMinusSrc1Alpha
        )
    })
}

fn format_capabilities(
    format: TextureFormat,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<&crate::TextureFormatCapabilities> {
    capabilities
        .formats
        .iter()
        .find(|candidate| candidate.format == format)
        .ok_or_else(|| invalid_descriptor("render pipeline", "attachment format is unavailable"))
}
