use std::collections::BTreeSet;

use crate::{
    BlendState, DepthBiasState, DescriptorValidationError, GraphicsCapabilities, GraphicsFeatures, PrimitiveTopology,
    RenderPipelineDescriptor, RhiError, RhiResult, StencilOperation, TextureFormat, TextureFormatFeatures,
    TextureUsages,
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
                DescriptorValidationError::ZeroVertexBufferStride,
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
                DescriptorValidationError::VertexBufferStrideMisaligned {
                    stride: buffer.array_stride,
                    alignment: 4,
                },
            ));
        }
        attribute_count = add_attribute_count(attribute_count, buffer.attributes.len())?;
        for attribute in &buffer.attributes {
            if !locations.insert(attribute.shader_location) {
                return Err(invalid_descriptor(
                    "render pipeline",
                    DescriptorValidationError::DuplicateVertexAttributeLocation {
                        location: attribute.shader_location,
                    },
                ));
            }
            if !attribute.offset.is_multiple_of(attribute.format.alignment()) {
                return Err(invalid_descriptor(
                    "render pipeline",
                    DescriptorValidationError::VertexAttributeOffsetMisaligned {
                        location: attribute.shader_location,
                        offset: attribute.offset,
                        alignment: attribute.format.alignment(),
                    },
                ));
            }
            if attribute
                .offset
                .checked_add(attribute.format.size())
                .is_none_or(|end| end > buffer.array_stride)
            {
                return Err(invalid_descriptor(
                    "render pipeline",
                    DescriptorValidationError::VertexAttributeExceedsStride {
                        location: attribute.shader_location,
                        offset: attribute.offset,
                        size: attribute.format.size(),
                        stride: buffer.array_stride,
                    },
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
            DescriptorValidationError::StripIndexFormatMismatch {
                topology: descriptor.primitive.topology,
                has_strip_index_format: descriptor.primitive.strip_index_format.is_some(),
            },
        ));
    }
    if descriptor.primitive.unclipped_depth && !capabilities.features.contains(GraphicsFeatures::DEPTH_CLIP_CONTROL) {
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
            DescriptorValidationError::ZeroMultiviewMask,
        ));
    }
    if !capabilities.features.contains(GraphicsFeatures::MULTIVIEW) {
        return Err(RhiError::RequiredFeatureMissing { feature: "MULTIVIEW" });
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
            DescriptorValidationError::SparseMultiviewMask {
                mask,
                expected: full_mask,
            },
        ));
    }
    Ok(())
}

fn validate_targets(descriptor: &RenderPipelineDescriptor, capabilities: &GraphicsCapabilities) -> RhiResult<()> {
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
            DescriptorValidationError::RenderPipelineHasNoAttachments,
        ));
    }
    let mut bytes_per_sample = 0u32;
    for target in targets.iter().flatten() {
        let format = format_capabilities(target.format, capabilities)?;
        if target.format.is_depth_stencil() || !format.allowed_usages.contains(TextureUsages::RENDER_ATTACHMENT) {
            return Err(invalid_descriptor(
                "render pipeline",
                DescriptorValidationError::ColorTargetFormatNotRenderable { format: target.format },
            ));
        }
        if target.blend.is_some() && !format.features.contains(TextureFormatFeatures::BLENDABLE) {
            return Err(invalid_descriptor(
                "render pipeline",
                DescriptorValidationError::ColorTargetFormatNotBlendable { format: target.format },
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
        if depth.is_depth_test_enabled() && !depth.format.has_depth_aspect() {
            return Err(invalid_descriptor(
                "render pipeline",
                DescriptorValidationError::DepthStateWithoutDepthAspect { format: depth.format },
            ));
        }
        if depth.format.has_depth_aspect() && depth.depth_write_enabled.is_none() {
            return Err(invalid_descriptor(
                "render pipeline",
                DescriptorValidationError::DepthFormatMissingWriteEnabled { format: depth.format },
            ));
        }
        let depth_compare_required = depth.depth_write_enabled == Some(true)
            || depth.stencil.front.depth_fail_op != StencilOperation::Keep
            || depth.stencil.back.depth_fail_op != StencilOperation::Keep;
        if depth.format.has_depth_aspect() && depth_compare_required && depth.depth_compare.is_none() {
            return Err(invalid_descriptor(
                "render pipeline",
                DescriptorValidationError::DepthCompareRequired { format: depth.format },
            ));
        }
        if depth.stencil.is_enabled() && !depth.format.has_stencil_aspect() {
            return Err(invalid_descriptor(
                "render pipeline",
                DescriptorValidationError::StencilStateWithoutStencilAspect { format: depth.format },
            ));
        }
        if !depth.format.is_depth_stencil() || !format.allowed_usages.contains(TextureUsages::RENDER_ATTACHMENT) {
            return Err(invalid_descriptor(
                "render pipeline",
                DescriptorValidationError::InvalidDepthStencilFormat { format: depth.format },
            ));
        }
        if !depth.bias.slope_scale.is_finite() || !depth.bias.clamp.is_finite() {
            return Err(invalid_descriptor(
                "render pipeline",
                DescriptorValidationError::NonFiniteDepthBias {
                    slope_scale: depth.bias.slope_scale,
                    clamp: depth.bias.clamp,
                },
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
                DescriptorValidationError::DepthBiasRequiresTriangleTopology {
                    topology: descriptor.primitive.topology,
                },
            ));
        }
    }
    Ok(())
}

fn depth_bias_enabled(state: DepthBiasState) -> bool {
    state.constant != 0 || state.slope_scale != 0.0 || state.clamp != 0.0
}

fn validate_multisample(descriptor: &RenderPipelineDescriptor, capabilities: &GraphicsCapabilities) -> RhiResult<()> {
    if descriptor.multisample.mask != u64::MAX {
        return Err(invalid_descriptor(
            "render pipeline",
            DescriptorValidationError::PartialSampleMaskUnsupported {
                mask: descriptor.multisample.mask,
            },
        ));
    }
    let sample_feature = match descriptor.multisample.count {
        1 => None,
        2 => Some(TextureFormatFeatures::MULTISAMPLE_X2),
        4 => Some(TextureFormatFeatures::MULTISAMPLE_X4),
        8 => Some(TextureFormatFeatures::MULTISAMPLE_X8),
        16 => Some(TextureFormatFeatures::MULTISAMPLE_X16),
        sample_count => {
            return Err(invalid_descriptor(
                "render pipeline",
                DescriptorValidationError::UnsupportedSampleCount { sample_count },
            ));
        }
    };
    if descriptor.multisample.alpha_to_coverage_enabled && sample_feature.is_none() {
        return Err(invalid_descriptor(
            "render pipeline",
            DescriptorValidationError::AlphaToCoverageRequiresMultisampling {
                sample_count: descriptor.multisample.count,
            },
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
            if !format_capabilities(format, capabilities)?.features.contains(feature) {
                return Err(invalid_descriptor(
                    "render pipeline",
                    DescriptorValidationError::FormatUnsupportedSampleCount {
                        format,
                        sample_count: descriptor.multisample.count,
                    },
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn add_attribute_count(total: usize, additional: usize) -> RhiResult<usize> {
    total.checked_add(additional).ok_or(invalid_descriptor(
        "render pipeline",
        DescriptorValidationError::VertexAttributeCountOverflow { total, additional },
    ))
}

/// Adds one colour target to a pipeline's bytes per sample the way WebGPU
/// counts it: the running total is padded to the format's alignment before
/// the format's cost is added, so target order changes the total.
pub(crate) fn add_color_attachment_bytes(total: u32, format: TextureFormat) -> RhiResult<u32> {
    let (Some(cost), Some(alignment)) = (
        format.color_attachment_bytes_per_sample(),
        format.color_attachment_alignment(),
    ) else {
        return Ok(total);
    };
    total
        .checked_next_multiple_of(alignment)
        .and_then(|aligned| aligned.checked_add(cost))
        .ok_or(invalid_descriptor(
            "render pipeline",
            DescriptorValidationError::ColorAttachmentByteCostOverflow { total, format },
        ))
}

pub(crate) fn validate_dual_source_blending(blend: Option<BlendState>, features: GraphicsFeatures) -> RhiResult<()> {
    if blend.is_some_and(uses_dual_source) && !features.contains(GraphicsFeatures::DUAL_SOURCE_BLENDING) {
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
        .ok_or(invalid_descriptor(
            "render pipeline",
            DescriptorValidationError::FormatUnavailable { format },
        ))
}
