use acacia_rhi::{
    ColorAttachment, DepthStencilAttachment, Face, FrontFace, IndexFormat, LoadOp,
    PrimitiveTopology, RhiError, RhiResult, StoreOp, TextureFormat, TextureUsages,
};
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLCullMode, MTLDepthClipMode, MTLIndexType, MTLLoadAction, MTLPrimitiveType,
    MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLStoreAction, MTLWinding,
};

use super::{
    bindings::{bind_render_resources, BoundGroup},
    render::{IndexBinding, PassSignature, VertexBinding},
    resources::{NativeBuffer, NativeRenderPipeline, NativeTextureView},
};

pub(super) fn bind_draw_state(
    encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    pipeline: &NativeRenderPipeline,
    groups: &[Option<BoundGroup>],
    vertex_buffers: &[Option<VertexBinding>],
    immediate_data: &[u8],
) -> RhiResult<()> {
    let immediate_data = &immediate_data[..pipeline.immediate_data_size as usize];
    bind_render_resources(encoder, &pipeline.vertex_abi, groups, immediate_data)?;
    if let Some(abi) = &pipeline.fragment_abi {
        bind_render_resources(encoder, abi, groups, immediate_data)?;
    }
    for (logical_slot, native_slot) in pipeline.vertex_buffer_slots.iter().enumerate() {
        let binding = vertex_buffers
            .get(logical_slot)
            .and_then(Option::as_ref)
            .ok_or_else(|| RhiError::InvalidDescriptor {
                object: "draw command",
                reason: format!("vertex buffer {logical_slot} is not bound"),
            })?;
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(
                Some(&binding.buffer.value),
                binding.offset as usize,
                *native_slot as usize,
            );
        }
    }
    Ok(())
}

pub(super) fn apply_pipeline_state(
    encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    pipeline: &NativeRenderPipeline,
) {
    encoder.setRenderPipelineState(&pipeline.value);
    encoder.setDepthStencilState(pipeline.depth_stencil.as_deref());
    encoder.setFrontFacingWinding(match pipeline.primitive.front_face {
        FrontFace::Ccw => MTLWinding::CounterClockwise,
        FrontFace::Cw => MTLWinding::Clockwise,
    });
    encoder.setCullMode(match pipeline.primitive.cull_mode {
        None => MTLCullMode::None,
        Some(Face::Front) => MTLCullMode::Front,
        Some(Face::Back) => MTLCullMode::Back,
    });
    encoder.setDepthClipMode(if pipeline.primitive.unclipped_depth {
        MTLDepthClipMode::Clamp
    } else {
        MTLDepthClipMode::Clip
    });
    encoder.setDepthBias_slopeScale_clamp(
        pipeline.depth_bias.constant as f32,
        pipeline.depth_bias.slope_scale,
        pipeline.depth_bias.clamp,
    );
}

pub(super) fn validate_pipeline_signature(
    pipeline: &NativeRenderPipeline,
    pass: &PassSignature,
) -> Result<(), String> {
    if pipeline.color_formats.as_ref()
        != pass
            .colors
            .iter()
            .map(|value| value.map(|(format, _)| format))
            .collect::<Vec<_>>()
            .as_slice()
        || pipeline.depth_stencil_format != pass.depth_stencil.map(|(format, _)| format)
        || pass
            .colors
            .iter()
            .flatten()
            .any(|(_, samples)| *samples != pipeline.sample_count)
        || pass
            .depth_stencil
            .is_some_and(|(_, samples)| samples != pipeline.sample_count)
    {
        Err("render pipeline attachment formats or sample count do not match the pass".to_string())
    } else {
        Ok(())
    }
}

pub(super) fn require_pipeline(
    pipeline: &Option<NativeRenderPipeline>,
    operation: usize,
    command: usize,
) -> RhiResult<&NativeRenderPipeline> {
    pipeline
        .as_ref()
        .ok_or_else(|| invalid(operation, command, "draw requires an active pipeline"))
}
pub(super) fn require_range(buffer: &NativeBuffer, offset: u64, size: u64) -> RhiResult<()> {
    if offset
        .checked_add(size)
        .is_some_and(|end| end <= buffer.descriptor.size)
    {
        Ok(())
    } else {
        Err(RhiError::InvalidDescriptor {
            object: "buffer binding",
            reason: "range is out of bounds".to_string(),
        })
    }
}
pub(super) fn require_attachment(view: &NativeTextureView, depth: bool) -> RhiResult<()> {
    if !view
        .descriptor
        .usage
        .contains(TextureUsages::RENDER_ATTACHMENT)
    {
        return Err(RhiError::UsageMismatch {
            reason: "attachment view lacks RENDER_ATTACHMENT usage".to_string(),
        });
    }
    if view.format.is_depth_stencil() != depth {
        return Err(RhiError::InvalidDescriptor {
            object: "render pass",
            reason: "color/depth attachment class is wrong".to_string(),
        });
    }
    Ok(())
}
pub(super) fn merge_extent(
    current: Option<(u32, u32, u32)>,
    view: &NativeTextureView,
) -> RhiResult<Option<(u32, u32, u32)>> {
    let value = (view.width, view.height, view.descriptor.sample_count);
    if current.is_some_and(|current| current != value) {
        Err(RhiError::InvalidDescriptor {
            object: "render pass",
            reason: "attachments have different extents or sample counts".to_string(),
        })
    } else {
        Ok(Some(value))
    }
}
pub(super) fn validate_resolve(
    source: &NativeTextureView,
    resolve: Option<&NativeTextureView>,
    format_supports_resolve: bool,
) -> RhiResult<()> {
    if let Some(resolve) = resolve {
        require_attachment(resolve, false)?;
        if source.descriptor.sample_count <= 1
            || resolve.descriptor.sample_count != 1
            || source.format != resolve.format
            || source.width != resolve.width
            || source.height != resolve.height
            || !format_supports_resolve
        {
            return Err(RhiError::InvalidDescriptor {
                object: "render pass",
                reason: "resolve attachment is incompatible".to_string(),
            });
        }
    }
    Ok(())
}
pub(super) fn validate_depth_attachment(
    view: &NativeTextureView,
    attachment: DepthStencilAttachment,
) -> RhiResult<()> {
    let has_depth = matches!(
        view.format,
        TextureFormat::Depth16Unorm
            | TextureFormat::Depth24Plus
            | TextureFormat::Depth24PlusStencil8
            | TextureFormat::Depth32Float
            | TextureFormat::Depth32FloatStencil8
    );
    let has_stencil = matches!(
        view.format,
        TextureFormat::Stencil8
            | TextureFormat::Depth24PlusStencil8
            | TextureFormat::Depth32FloatStencil8
    );
    if attachment.depth_ops.is_none() && attachment.stencil_ops.is_none()
        || attachment.depth_ops.is_some()
            && (!has_depth || view.aspect == acacia_rhi::TextureAspect::StencilOnly)
        || attachment.stencil_ops.is_some()
            && (!has_stencil || view.aspect == acacia_rhi::TextureAspect::DepthOnly)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "render pass",
            reason: "depth/stencil operations do not match the attachment aspect".to_string(),
        });
    }
    Ok(())
}
pub(super) fn configure_depth_attachment(
    descriptor: &MTLRenderPassDescriptor,
    view: &NativeTextureView,
    attachment: DepthStencilAttachment,
) {
    if let Some(ops) = attachment.depth_ops {
        let native = descriptor.depthAttachment();
        native.setTexture(Some(&view.value));
        native.setLoadAction(load_action(ops.load));
        native.setStoreAction(store_action(ops.store));
        if let LoadOp::Clear(value) = ops.load {
            native.setClearDepth(f64::from(value));
        }
    }
    if let Some(ops) = attachment.stencil_ops {
        let native = descriptor.stencilAttachment();
        native.setTexture(Some(&view.value));
        native.setLoadAction(load_action(ops.load));
        native.setStoreAction(store_action(ops.store));
        if let LoadOp::Clear(value) = ops.load {
            native.setClearStencil(value);
        }
    }
}
pub(super) fn load_action<T>(value: LoadOp<T>) -> MTLLoadAction {
    match value {
        LoadOp::Load => MTLLoadAction::Load,
        LoadOp::Clear(_) => MTLLoadAction::Clear,
    }
}
pub(super) fn store_action(value: StoreOp) -> MTLStoreAction {
    match value {
        StoreOp::Store => MTLStoreAction::Store,
        StoreOp::Discard => MTLStoreAction::DontCare,
    }
}
pub(super) fn color_store_action(value: &ColorAttachment) -> MTLStoreAction {
    match (value.resolve_target.is_some(), value.ops.store) {
        (false, store) => store_action(store),
        (true, StoreOp::Store) => MTLStoreAction::StoreAndMultisampleResolve,
        (true, StoreOp::Discard) => MTLStoreAction::MultisampleResolve,
    }
}
pub(super) fn primitive_type(value: PrimitiveTopology) -> MTLPrimitiveType {
    match value {
        PrimitiveTopology::PointList => MTLPrimitiveType::Point,
        PrimitiveTopology::LineList => MTLPrimitiveType::Line,
        PrimitiveTopology::LineStrip => MTLPrimitiveType::LineStrip,
        PrimitiveTopology::TriangleList => MTLPrimitiveType::Triangle,
        PrimitiveTopology::TriangleStrip => MTLPrimitiveType::TriangleStrip,
    }
}
pub(super) fn index_type(value: IndexFormat) -> MTLIndexType {
    match value {
        IndexFormat::Uint16 => MTLIndexType::UInt16,
        IndexFormat::Uint32 => MTLIndexType::UInt32,
    }
}
pub(super) fn index_size(value: IndexFormat) -> u64 {
    match value {
        IndexFormat::Uint16 => 2,
        IndexFormat::Uint32 => 4,
    }
}
pub(super) fn index_byte_offset(binding: &IndexBinding, first: u32, count: u32) -> RhiResult<u64> {
    let size = index_size(binding.format);
    let relative =
        u64::from(first)
            .checked_mul(size)
            .ok_or_else(|| RhiError::InvalidDescriptor {
                object: "indexed draw",
                reason: "index offset overflowed".to_string(),
            })?;
    let bytes = u64::from(count)
        .checked_mul(size)
        .ok_or_else(|| RhiError::InvalidDescriptor {
            object: "indexed draw",
            reason: "index count overflowed".to_string(),
        })?;
    if relative
        .checked_add(bytes)
        .is_none_or(|end| end > binding.size)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "indexed draw",
            reason: "index range exceeds the bound slice".to_string(),
        });
    }
    Ok(binding.offset + relative)
}

pub(super) fn validate_strip_index_format(
    pipeline: &NativeRenderPipeline,
    binding: &IndexBinding,
) -> RhiResult<()> {
    if pipeline
        .primitive
        .strip_index_format
        .is_some_and(|expected| expected != binding.format)
    {
        Err(RhiError::InvalidDescriptor {
            object: "indexed draw",
            reason: "index format does not match the strip pipeline".to_string(),
        })
    } else {
        Ok(())
    }
}
pub(super) fn invalid(operation: usize, command: usize, reason: impl Into<String>) -> RhiError {
    RhiError::InvalidCommand {
        operation,
        command: Some(command),
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn topology_translation_preserves_strips() {
        assert_eq!(
            primitive_type(PrimitiveTopology::LineStrip),
            MTLPrimitiveType::LineStrip
        );
        assert_eq!(
            primitive_type(PrimitiveTopology::TriangleStrip),
            MTLPrimitiveType::TriangleStrip
        );
    }
}
