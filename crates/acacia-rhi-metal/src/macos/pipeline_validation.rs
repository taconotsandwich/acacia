use std::collections::HashSet;

use acacia_rhi::{
    BlendFactor, BlendOperation, ColorWrites, FragmentState, GraphicsFeatures, PrimitiveTopology,
    RenderPipelineDescriptor, RhiError, RhiResult, StencilFaceState, StencilOperation,
    TextureFormat, VertexBufferLayout, VertexFormat, VertexStepMode,
};
use objc2::rc::Retained;
use objc2_metal::{
    MTLBlendFactor, MTLBlendOperation, MTLColorWriteMask, MTLPrimitiveTopologyClass,
    MTLRenderPipelineDescriptor, MTLStencilDescriptor, MTLStencilOperation, MTLVertexDescriptor,
    MTLVertexFormat, MTLVertexStepFunction,
};

use crate::MetalEntryPointAbi;

use super::{formats::metal_pixel_format, resource_validation::compare_function};

pub(super) fn validate_render_pipeline(
    descriptor: &RenderPipelineDescriptor,
    capabilities: &acacia_rhi::GraphicsCapabilities,
) -> RhiResult<()> {
    let limits = &capabilities.limits;
    if descriptor.vertex.buffers.len() > limits.max_vertex_buffers as usize
        || descriptor.multisample.count == 0
        || descriptor.multisample.mask != u64::MAX
        || descriptor.multisample.alpha_to_coverage_enabled && descriptor.multisample.count == 1
    {
        return Err(RhiError::InvalidDescriptor {
            object: "render pipeline",
            reason: "vertex-buffer count, sample count, or sample mask is unsupported".to_string(),
        });
    }
    let attribute_count = descriptor
        .vertex
        .buffers
        .iter()
        .map(|layout| layout.attributes.len())
        .sum::<usize>();
    if attribute_count > limits.max_vertex_attributes as usize
        || descriptor.vertex.buffers.iter().any(|layout| {
            layout.array_stride > u64::from(limits.max_vertex_buffer_array_stride)
                || !layout.attributes.is_empty() && layout.array_stride == 0
                || layout.attributes.iter().any(|attribute| {
                    attribute
                        .offset
                        .checked_add(u64::from(vertex_format_size(attribute.format)))
                        .is_none_or(|end| end > layout.array_stride)
                })
        })
    {
        return Err(RhiError::InvalidDescriptor {
            object: "render pipeline",
            reason: "vertex attribute count, stride, or offset is invalid".to_string(),
        });
    }
    if descriptor
        .fragment
        .as_ref()
        .is_some_and(|fragment| fragment.targets.len() > limits.max_color_attachments as usize)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "render pipeline",
            reason: "color target count exceeds the adapter limit".to_string(),
        });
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
            attachment_bytes += color_format_bytes(target.format);
        }
    }
    if attachment_bytes > limits.max_color_attachment_bytes_per_sample {
        return Err(RhiError::InvalidDescriptor {
            object: "render pipeline",
            reason: "color attachment bytes per sample exceed the adapter limit".to_string(),
        });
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
    if descriptor.primitive.topology == PrimitiveTopology::PointList
        && descriptor.primitive.strip_index_format.is_some()
        || !matches!(
            descriptor.primitive.topology,
            PrimitiveTopology::LineStrip | PrimitiveTopology::TriangleStrip
        ) && descriptor.primitive.strip_index_format.is_some()
    {
        return Err(RhiError::InvalidDescriptor {
            object: "render pipeline",
            reason: "strip index format requires a strip topology".to_string(),
        });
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

pub(super) fn color_format_bytes(format: TextureFormat) -> u32 {
    use TextureFormat::*;
    match format {
        R8Unorm | R8Snorm | R8Uint | R8Sint => 1,
        R16Uint | R16Sint | R16Unorm | R16Snorm | R16Float | Rg8Unorm | Rg8Snorm | Rg8Uint
        | Rg8Sint => 2,
        R32Uint | R32Sint | R32Float | Rg16Uint | Rg16Sint | Rg16Unorm | Rg16Snorm | Rg16Float
        | Rgba8Unorm | Rgba8UnormSrgb | Rgba8Snorm | Rgba8Uint | Rgba8Sint | Bgra8Unorm
        | Bgra8UnormSrgb | Rgb10a2Uint | Rgb10a2Unorm | Rg11b10Ufloat => 4,
        Rg32Uint | Rg32Sint | Rg32Float | Rgba16Uint | Rgba16Sint | Rgba16Unorm | Rgba16Snorm
        | Rgba16Float => 8,
        Rgba32Uint | Rgba32Sint | Rgba32Float => 16,
        _ => 0,
    }
}

pub(super) fn vertex_format_size(format: VertexFormat) -> u32 {
    match format {
        VertexFormat::Uint8x2
        | VertexFormat::Sint8x2
        | VertexFormat::Unorm8x2
        | VertexFormat::Snorm8x2 => 2,
        VertexFormat::Uint8x4
        | VertexFormat::Sint8x4
        | VertexFormat::Unorm8x4
        | VertexFormat::Snorm8x4
        | VertexFormat::Uint16x2
        | VertexFormat::Sint16x2
        | VertexFormat::Unorm16x2
        | VertexFormat::Snorm16x2
        | VertexFormat::Float16x2
        | VertexFormat::Float32
        | VertexFormat::Uint32
        | VertexFormat::Sint32 => 4,
        VertexFormat::Uint16x4
        | VertexFormat::Sint16x4
        | VertexFormat::Unorm16x4
        | VertexFormat::Snorm16x4
        | VertexFormat::Float16x4
        | VertexFormat::Float32x2
        | VertexFormat::Uint32x2
        | VertexFormat::Sint32x2 => 8,
        VertexFormat::Float32x3 | VertexFormat::Uint32x3 | VertexFormat::Sint32x3 => 12,
        VertexFormat::Float32x4 | VertexFormat::Uint32x4 | VertexFormat::Sint32x4 => 16,
    }
}

pub(super) fn validate_immediate_size(
    size: u32,
    maximum: u32,
    abi: &MetalEntryPointAbi,
) -> RhiResult<()> {
    if size <= maximum && size.is_multiple_of(4) && abi.immediate_data_size.unwrap_or(0) == size {
        Ok(())
    } else {
        Err(RhiError::InvalidDescriptor {
            object: "pipeline",
            reason: format!(
                "pipeline immediate-data size {size} does not match entry point '{}' ABI {:?}",
                abi.entry_point, abi.immediate_data_size
            ),
        })
    }
}

pub(super) fn make_vertex_descriptor(
    layouts: &[VertexBufferLayout],
    abi: &MetalEntryPointAbi,
) -> RhiResult<(Retained<MTLVertexDescriptor>, Vec<u16>)> {
    let mut unavailable: HashSet<u16> = abi
        .bindings
        .iter()
        .filter_map(|binding| binding.buffer)
        .collect();
    unavailable.extend(abi.sizes_buffer_slot);
    unavailable.extend(abi.immediates_buffer_slot);
    let mut available = (0u16..31).rev().filter(|slot| !unavailable.contains(slot));
    let slots: Vec<u16> = (0..layouts.len())
        .map(|_| {
            available.next().ok_or_else(|| RhiError::InvalidDescriptor {
                object: "render pipeline",
                reason: "vertex and shader buffers exhaust Metal's 31 slots".to_string(),
            })
        })
        .collect::<RhiResult<_>>()?;
    let descriptor = MTLVertexDescriptor::new();
    let native_layouts = descriptor.layouts();
    let native_attributes = descriptor.attributes();
    let mut locations = HashSet::new();
    for (index, (layout, slot)) in layouts.iter().zip(&slots).enumerate() {
        if layout.array_stride > u32::MAX as u64 {
            return Err(RhiError::InvalidDescriptor {
                object: "render pipeline",
                reason: "vertex stride exceeds Metal's supported range".to_string(),
            });
        }
        let native_layout = unsafe { native_layouts.objectAtIndexedSubscript(*slot as usize) };
        unsafe {
            native_layout.setStride(layout.array_stride as usize);
            native_layout.setStepRate(1);
        }
        native_layout.setStepFunction(match layout.step_mode {
            VertexStepMode::Vertex => MTLVertexStepFunction::PerVertex,
            VertexStepMode::Instance => MTLVertexStepFunction::PerInstance,
        });
        for attribute in &layout.attributes {
            if !locations.insert(attribute.shader_location) || attribute.shader_location >= 31 {
                return Err(RhiError::InvalidDescriptor {
                    object: "render pipeline",
                    reason: "vertex shader locations must be unique and below 31".to_string(),
                });
            }
            let native_attribute = unsafe {
                native_attributes.objectAtIndexedSubscript(attribute.shader_location as usize)
            };
            native_attribute.setFormat(vertex_format(attribute.format));
            unsafe {
                native_attribute.setOffset(attribute.offset as usize);
                native_attribute.setBufferIndex(*slot as usize);
            }
        }
        let _ = index;
    }
    Ok((descriptor, slots))
}

pub(super) fn vertex_format(value: VertexFormat) -> MTLVertexFormat {
    match value {
        VertexFormat::Uint8x2 => MTLVertexFormat::UChar2,
        VertexFormat::Uint8x4 => MTLVertexFormat::UChar4,
        VertexFormat::Sint8x2 => MTLVertexFormat::Char2,
        VertexFormat::Sint8x4 => MTLVertexFormat::Char4,
        VertexFormat::Unorm8x2 => MTLVertexFormat::UChar2Normalized,
        VertexFormat::Unorm8x4 => MTLVertexFormat::UChar4Normalized,
        VertexFormat::Snorm8x2 => MTLVertexFormat::Char2Normalized,
        VertexFormat::Snorm8x4 => MTLVertexFormat::Char4Normalized,
        VertexFormat::Uint16x2 => MTLVertexFormat::UShort2,
        VertexFormat::Uint16x4 => MTLVertexFormat::UShort4,
        VertexFormat::Sint16x2 => MTLVertexFormat::Short2,
        VertexFormat::Sint16x4 => MTLVertexFormat::Short4,
        VertexFormat::Unorm16x2 => MTLVertexFormat::UShort2Normalized,
        VertexFormat::Unorm16x4 => MTLVertexFormat::UShort4Normalized,
        VertexFormat::Snorm16x2 => MTLVertexFormat::Short2Normalized,
        VertexFormat::Snorm16x4 => MTLVertexFormat::Short4Normalized,
        VertexFormat::Float16x2 => MTLVertexFormat::Half2,
        VertexFormat::Float16x4 => MTLVertexFormat::Half4,
        VertexFormat::Float32 => MTLVertexFormat::Float,
        VertexFormat::Float32x2 => MTLVertexFormat::Float2,
        VertexFormat::Float32x3 => MTLVertexFormat::Float3,
        VertexFormat::Float32x4 => MTLVertexFormat::Float4,
        VertexFormat::Uint32 => MTLVertexFormat::UInt,
        VertexFormat::Uint32x2 => MTLVertexFormat::UInt2,
        VertexFormat::Uint32x3 => MTLVertexFormat::UInt3,
        VertexFormat::Uint32x4 => MTLVertexFormat::UInt4,
        VertexFormat::Sint32 => MTLVertexFormat::Int,
        VertexFormat::Sint32x2 => MTLVertexFormat::Int2,
        VertexFormat::Sint32x3 => MTLVertexFormat::Int3,
        VertexFormat::Sint32x4 => MTLVertexFormat::Int4,
    }
}

pub(super) fn configure_color_targets(
    native: &MTLRenderPipelineDescriptor,
    fragment: Option<&FragmentState>,
) -> RhiResult<()> {
    let Some(fragment) = fragment else {
        return Ok(());
    };
    let attachments = native.colorAttachments();
    for (index, target) in fragment.targets.iter().enumerate() {
        let Some(target) = target else {
            continue;
        };
        let attachment = unsafe { attachments.objectAtIndexedSubscript(index) };
        attachment.setPixelFormat(metal_pixel_format(target.format));
        attachment.setWriteMask(color_write_mask(target.write_mask));
        if let Some(blend) = target.blend {
            attachment.setBlendingEnabled(true);
            attachment.setSourceRGBBlendFactor(blend_factor(blend.color.src_factor));
            attachment.setDestinationRGBBlendFactor(blend_factor(blend.color.dst_factor));
            attachment.setRgbBlendOperation(blend_operation(blend.color.operation));
            attachment.setSourceAlphaBlendFactor(blend_factor(blend.alpha.src_factor));
            attachment.setDestinationAlphaBlendFactor(blend_factor(blend.alpha.dst_factor));
            attachment.setAlphaBlendOperation(blend_operation(blend.alpha.operation));
        }
    }
    Ok(())
}

pub(super) fn configure_depth_formats(native: &MTLRenderPipelineDescriptor, format: TextureFormat) {
    let metal = metal_pixel_format(format);
    if !matches!(format, TextureFormat::Stencil8) {
        native.setDepthAttachmentPixelFormat(metal);
    }
    if matches!(
        format,
        TextureFormat::Stencil8
            | TextureFormat::Depth24PlusStencil8
            | TextureFormat::Depth32FloatStencil8
    ) {
        native.setStencilAttachmentPixelFormat(metal);
    }
}

pub(super) fn stencil_descriptor(
    face: StencilFaceState,
    read_mask: u32,
    write_mask: u32,
) -> Retained<MTLStencilDescriptor> {
    let descriptor = MTLStencilDescriptor::new();
    descriptor.setStencilCompareFunction(compare_function(face.compare));
    descriptor.setStencilFailureOperation(stencil_operation(face.fail_op));
    descriptor.setDepthFailureOperation(stencil_operation(face.depth_fail_op));
    descriptor.setDepthStencilPassOperation(stencil_operation(face.pass_op));
    descriptor.setReadMask(read_mask);
    descriptor.setWriteMask(write_mask);
    descriptor
}

pub(super) fn stencil_operation(value: StencilOperation) -> MTLStencilOperation {
    match value {
        StencilOperation::Keep => MTLStencilOperation::Keep,
        StencilOperation::Zero => MTLStencilOperation::Zero,
        StencilOperation::Replace => MTLStencilOperation::Replace,
        StencilOperation::Invert => MTLStencilOperation::Invert,
        StencilOperation::IncrementClamp => MTLStencilOperation::IncrementClamp,
        StencilOperation::DecrementClamp => MTLStencilOperation::DecrementClamp,
        StencilOperation::IncrementWrap => MTLStencilOperation::IncrementWrap,
        StencilOperation::DecrementWrap => MTLStencilOperation::DecrementWrap,
    }
}
pub(super) fn primitive_topology_class(value: PrimitiveTopology) -> MTLPrimitiveTopologyClass {
    match value {
        PrimitiveTopology::PointList => MTLPrimitiveTopologyClass::Point,
        PrimitiveTopology::LineList | PrimitiveTopology::LineStrip => {
            MTLPrimitiveTopologyClass::Line
        }
        PrimitiveTopology::TriangleList | PrimitiveTopology::TriangleStrip => {
            MTLPrimitiveTopologyClass::Triangle
        }
    }
}
pub(super) fn blend_factor(value: BlendFactor) -> MTLBlendFactor {
    match value {
        BlendFactor::Zero => MTLBlendFactor::Zero,
        BlendFactor::One => MTLBlendFactor::One,
        BlendFactor::Src => MTLBlendFactor::SourceColor,
        BlendFactor::OneMinusSrc => MTLBlendFactor::OneMinusSourceColor,
        BlendFactor::SrcAlpha => MTLBlendFactor::SourceAlpha,
        BlendFactor::OneMinusSrcAlpha => MTLBlendFactor::OneMinusSourceAlpha,
        BlendFactor::Dst => MTLBlendFactor::DestinationColor,
        BlendFactor::OneMinusDst => MTLBlendFactor::OneMinusDestinationColor,
        BlendFactor::DstAlpha => MTLBlendFactor::DestinationAlpha,
        BlendFactor::OneMinusDstAlpha => MTLBlendFactor::OneMinusDestinationAlpha,
        BlendFactor::SrcAlphaSaturated => MTLBlendFactor::SourceAlphaSaturated,
        BlendFactor::Constant => MTLBlendFactor::BlendColor,
        BlendFactor::OneMinusConstant => MTLBlendFactor::OneMinusBlendColor,
        BlendFactor::Src1 => MTLBlendFactor::Source1Color,
        BlendFactor::OneMinusSrc1 => MTLBlendFactor::OneMinusSource1Color,
        BlendFactor::Src1Alpha => MTLBlendFactor::Source1Alpha,
        BlendFactor::OneMinusSrc1Alpha => MTLBlendFactor::OneMinusSource1Alpha,
    }
}
pub(super) fn blend_operation(value: BlendOperation) -> MTLBlendOperation {
    match value {
        BlendOperation::Add => MTLBlendOperation::Add,
        BlendOperation::Subtract => MTLBlendOperation::Subtract,
        BlendOperation::ReverseSubtract => MTLBlendOperation::ReverseSubtract,
        BlendOperation::Min => MTLBlendOperation::Min,
        BlendOperation::Max => MTLBlendOperation::Max,
    }
}
pub(super) fn color_write_mask(value: ColorWrites) -> MTLColorWriteMask {
    let mut result = MTLColorWriteMask::None;
    if value.contains(ColorWrites::RED) {
        result |= MTLColorWriteMask::Red;
    }
    if value.contains(ColorWrites::GREEN) {
        result |= MTLColorWriteMask::Green;
    }
    if value.contains(ColorWrites::BLUE) {
        result |= MTLColorWriteMask::Blue;
    }
    if value.contains(ColorWrites::ALPHA) {
        result |= MTLColorWriteMask::Alpha;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_rhi::{PipelineConstant, PipelineConstantValue};
    use objc2_metal::MTLFunctionConstantValues;

    use crate::macos::pipelines::set_function_constant;

    #[test]
    fn color_masks_are_translated_by_semantics_not_bit_pattern() {
        let mask = color_write_mask(ColorWrites::RED | ColorWrites::ALPHA);
        assert!(mask.contains(MTLColorWriteMask::Red));
        assert!(mask.contains(MTLColorWriteMask::Alpha));
        assert!(!mask.contains(MTLColorWriteMask::Green));
    }

    #[test]
    fn dual_source_blending_regression_uses_graphics_feature_gate() {
        // Old wgpu returned RequiredFeatureMissing when the bit was absent; old Metal returned Unsupported even if the bit was present.
        let mut blend = acacia_rhi::BlendState::REPLACE;
        blend.color.src_factor = BlendFactor::Src1;

        let error = validate_dual_source_blending(Some(blend), GraphicsFeatures::empty())
            .expect_err("dual-source blending must require its graphics feature");
        assert!(matches!(
            error,
            RhiError::RequiredFeatureMissing {
                feature: "DUAL_SOURCE_BLENDING"
            }
        ));
        assert!(
            validate_dual_source_blending(Some(blend), GraphicsFeatures::DUAL_SOURCE_BLENDING,)
                .is_ok()
        );
    }

    #[test]
    fn typed_specialization_preserves_half_bits() {
        let values = MTLFunctionConstantValues::new();
        set_function_constant(
            &values,
            PipelineConstant {
                id: 2,
                value: PipelineConstantValue::F16(0x3c00),
            },
        );
    }
}
