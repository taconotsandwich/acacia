use std::collections::HashSet;

use acacia_rhi::{
    BlendFactor, BlendOperation, ColorWrites, FragmentState, PrimitiveTopology, RhiError, RhiResult, ShaderAbiEntry,
    StencilFaceState, StencilOperation, TextureFormat, VertexBufferLayout, VertexFormat, VertexStepMode,
};
use objc2::rc::Retained;
use objc2_metal::{
    MTLBlendFactor, MTLBlendOperation, MTLColorWriteMask, MTLPrimitiveTopologyClass, MTLRenderPipelineDescriptor,
    MTLStencilDescriptor, MTLStencilOperation, MTLVertexDescriptor, MTLVertexFormat, MTLVertexStepFunction,
};

use crate::MetalEntryPointExtension;

use super::{formats::metal_pixel_format, resource_validation::compare_function};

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
        // SAFETY: render pipeline validation keeps the targets within max_color_attachments, 8, the
        // length of Metal's color attachment array.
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
        TextureFormat::Stencil8 | TextureFormat::Depth24PlusStencil8 | TextureFormat::Depth32FloatStencil8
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
        PrimitiveTopology::LineList | PrimitiveTopology::LineStrip => MTLPrimitiveTopologyClass::Line,
        PrimitiveTopology::TriangleList | PrimitiveTopology::TriangleStrip => MTLPrimitiveTopologyClass::Triangle,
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

pub(super) fn make_vertex_descriptor(
    layouts: &[VertexBufferLayout],
    abi: &ShaderAbiEntry<MetalEntryPointExtension>,
) -> RhiResult<(Retained<MTLVertexDescriptor>, Vec<u16>)> {
    let mut unavailable: HashSet<u16> = abi
        .extension
        .bindings
        .iter()
        .filter_map(|binding| binding.buffer)
        .collect();
    unavailable.extend(abi.extension.sizes_buffer_slot);
    unavailable.extend(abi.extension.immediates_buffer_slot);
    let mut available = (0u16..31).rev().filter(|slot| !unavailable.contains(slot));
    let slots: Vec<u16> = (0..layouts.len())
        .map(|_| {
            available.next().ok_or(RhiError::InvalidDescriptor {
                object: "render pipeline",
                reason: acacia_rhi::DescriptorValidationError::VertexBufferSlotsExhausted { limit: 31 },
            })
        })
        .collect::<RhiResult<_>>()?;
    let descriptor = MTLVertexDescriptor::new();
    let native_layouts = descriptor.layouts();
    let native_attributes = descriptor.attributes();
    let mut locations = HashSet::new();
    for (layout, slot) in layouts.iter().zip(&slots) {
        if layout.array_stride > u32::MAX as u64 {
            return Err(RhiError::InvalidDescriptor {
                object: "render pipeline",
                reason: acacia_rhi::DescriptorValidationError::VertexBufferStrideExceedsBackendRange {
                    stride: layout.array_stride,
                    max: u64::from(u32::MAX),
                },
            });
        }
        // SAFETY: the slot was drawn from Metal's 31 buffer slots above.
        let native_layout = unsafe { native_layouts.objectAtIndexedSubscript(*slot as usize) };
        // SAFETY: the stride passed the device's stride limit and is a multiple of 4, and a step
        // rate of 1 is valid for every step function.
        unsafe {
            native_layout.setStride(layout.array_stride as usize);
            native_layout.setStepRate(1);
        }
        native_layout.setStepFunction(match layout.step_mode {
            VertexStepMode::Vertex => MTLVertexStepFunction::PerVertex,
            VertexStepMode::Instance => MTLVertexStepFunction::PerInstance,
        });
        for attribute in &layout.attributes {
            if !locations.insert(attribute.shader_location) {
                return Err(RhiError::InvalidDescriptor {
                    object: "render pipeline",
                    reason: acacia_rhi::DescriptorValidationError::DuplicateVertexAttributeLocation {
                        location: attribute.shader_location,
                    },
                });
            }
            if attribute.shader_location >= 31 {
                return Err(RhiError::InvalidDescriptor {
                    object: "render pipeline",
                    reason: acacia_rhi::DescriptorValidationError::VertexAttributeLocationExceedsLimit {
                        location: attribute.shader_location,
                        limit: 30,
                    },
                });
            }
            // SAFETY: the location was checked to be below 31 just above, the length of Metal's
            // attribute array.
            let native_attribute =
                unsafe { native_attributes.objectAtIndexedSubscript(attribute.shader_location as usize) };
            native_attribute.setFormat(vertex_format(attribute.format));
            // SAFETY: render pipeline validation keeps the attribute aligned and inside the
            // layout's stride, and the buffer index is one of the 31 slots drawn above.
            unsafe {
                native_attribute.setOffset(attribute.offset as usize);
                native_attribute.setBufferIndex(*slot as usize);
            }
        }
    }
    Ok((descriptor, slots))
}

#[cfg(test)]
#[path = "../tests/macos/pipeline_mapping/mod.rs"]
mod tests;
