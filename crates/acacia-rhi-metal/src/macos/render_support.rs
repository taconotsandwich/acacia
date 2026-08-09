use acacia_rhi::{
    AttachmentOps, ColorAttachment, DepthStencilAttachment, Face, FrontFace, IndexFormat, LoadOp,
    MemoryIntent, PrimitiveTopology, RhiError, RhiResult, StoreOp, TextureFormat, TextureUsages,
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
    let immediate_data = &immediate_data[..pipeline.descriptor.immediate_data_size as usize];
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
    encoder.setFrontFacingWinding(match pipeline.descriptor.primitive.front_face {
        FrontFace::Ccw => MTLWinding::CounterClockwise,
        FrontFace::Cw => MTLWinding::Clockwise,
    });
    encoder.setCullMode(match pipeline.descriptor.primitive.cull_mode {
        None => MTLCullMode::None,
        Some(Face::Front) => MTLCullMode::Front,
        Some(Face::Back) => MTLCullMode::Back,
    });
    encoder.setDepthClipMode(if pipeline.descriptor.primitive.unclipped_depth {
        MTLDepthClipMode::Clamp
    } else {
        MTLDepthClipMode::Clip
    });
    let depth_bias = pipeline
        .descriptor
        .depth_stencil
        .map_or_else(Default::default, |depth| depth.bias);
    encoder.setDepthBias_slopeScale_clamp(
        depth_bias.constant as f32,
        depth_bias.slope_scale,
        depth_bias.clamp,
    );
}

pub(super) fn validate_pipeline_signature(
    pipeline: &NativeRenderPipeline,
    pass: &PassSignature,
) -> Result<(), String> {
    let color_formats = pipeline
        .descriptor
        .fragment
        .as_ref()
        .map_or_else(Vec::new, |fragment| {
            fragment
                .targets
                .iter()
                .map(|target| target.map(|value| value.format))
                .collect()
        });
    if color_formats
        != pass
            .colors
            .iter()
            .map(|value| value.map(|(format, _)| format))
            .collect::<Vec<_>>()
        || pipeline.descriptor.depth_stencil.map(|value| value.format)
            != pass.depth_stencil.map(|(format, _)| format)
        || pass
            .colors
            .iter()
            .flatten()
            .any(|(_, samples)| *samples != pipeline.descriptor.multisample.count)
        || pass
            .depth_stencil
            .is_some_and(|(_, samples)| samples != pipeline.descriptor.multisample.count)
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
        .texture_descriptor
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
    let extent = view.extent();
    let value = (
        extent.width,
        extent.height,
        view.texture_descriptor.sample_count,
    );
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
        if source.texture_descriptor.sample_count <= 1
            || resolve.texture_descriptor.sample_count != 1
            || source.format != resolve.format
            || source.extent() != resolve.extent()
            || !format_supports_resolve
        {
            return Err(RhiError::InvalidDescriptor {
                object: "render pass",
                reason: "resolve attachment is incompatible".to_string(),
            });
        }
        validate_transient_resolve_destination(resolve.texture_descriptor.memory)?;
    }
    Ok(())
}
pub(super) fn validate_transient_ops<T: Copy>(
    memory: MemoryIntent,
    ops: AttachmentOps<T>,
    object: &'static str,
) -> RhiResult<()> {
    if memory == MemoryIntent::TransientAttachment
        && (!matches!(ops.load, LoadOp::Clear(_)) || ops.store != StoreOp::Discard)
    {
        return Err(RhiError::UsageMismatch {
            reason: format!("transient {object} requires clear-load and discard-store operations"),
        });
    }
    Ok(())
}
fn validate_transient_depth_aspects(
    memory: MemoryIntent,
    selected_depth: bool,
    writes_depth: bool,
    selected_stencil: bool,
    writes_stencil: bool,
) -> RhiResult<()> {
    if memory == MemoryIntent::TransientAttachment
        && (selected_depth && !writes_depth || selected_stencil && !writes_stencil)
    {
        return Err(RhiError::UsageMismatch {
            reason: "transient depth/stencil attachments cannot leave an aspect read-only"
                .to_string(),
        });
    }
    Ok(())
}
fn validate_transient_resolve_destination(memory: MemoryIntent) -> RhiResult<()> {
    if memory == MemoryIntent::TransientAttachment {
        return Err(RhiError::UsageMismatch {
            reason: "a transient attachment cannot be a resolve target".to_string(),
        });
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
    let selected_depth = has_depth && view.aspect != acacia_rhi::TextureAspect::StencilOnly;
    let selected_stencil = has_stencil && view.aspect != acacia_rhi::TextureAspect::DepthOnly;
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
    validate_transient_depth_aspects(
        view.texture_descriptor.memory,
        selected_depth,
        attachment.depth_ops.is_some(),
        selected_stencil,
        attachment.stencil_ops.is_some(),
    )?;
    if let Some(ops) = attachment.depth_ops {
        validate_transient_ops(view.texture_descriptor.memory, ops, "depth attachment")?;
    }
    if let Some(ops) = attachment.stencil_ops {
        validate_transient_ops(view.texture_descriptor.memory, ops, "stencil attachment")?;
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
        .descriptor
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
    fn transient_render_attachment_regression_enforces_all_four_rules() {
        // Old wgpu rejected all four invalid cases; old Metal accepted all four.
        let clear_discard = AttachmentOps {
            load: LoadOp::Clear(0.0_f32),
            store: StoreOp::Discard,
        };
        assert!(validate_transient_ops(
            MemoryIntent::TransientAttachment,
            AttachmentOps::<f32> {
                load: LoadOp::Load,
                store: StoreOp::Discard,
            },
            "color attachment",
        )
        .is_err());
        assert!(validate_transient_ops(
            MemoryIntent::TransientAttachment,
            AttachmentOps {
                load: LoadOp::Clear(0.0_f32),
                store: StoreOp::Store,
            },
            "color attachment",
        )
        .is_err());
        assert!(validate_transient_depth_aspects(
            MemoryIntent::TransientAttachment,
            true,
            false,
            false,
            false,
        )
        .is_err());
        assert!(validate_transient_resolve_destination(MemoryIntent::TransientAttachment).is_err());
        assert!(validate_transient_ops(
            MemoryIntent::TransientAttachment,
            clear_discard,
            "depth attachment",
        )
        .is_ok());
    }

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
