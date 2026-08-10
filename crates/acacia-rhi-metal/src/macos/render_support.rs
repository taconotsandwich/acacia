use std::collections::HashSet;

use acacia_rhi::{
    AttachmentOps, Color, ColorAttachment, DepthStencilAttachment, Face, FrontFace,
    GraphicsCapabilities, GraphicsFeatures, IndexFormat, LoadOp, MemoryIntent, PrimitiveTopology,
    RhiError, RhiResult, StoreOp, TextureFormat, TextureFormatFeatures, TextureUsages,
    TextureViewDimension,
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
    if view.mip_level_count != 1 {
        return Err(RhiError::InvalidDescriptor {
            object: "render pass",
            reason: "attachment view must select exactly one mip level".to_string(),
        });
    }
    if !matches!(
        view.dimension,
        TextureViewDimension::D2 | TextureViewDimension::D2Array
    ) {
        return Err(RhiError::InvalidDescriptor {
            object: "render pass",
            reason: "attachment view must use a 2D or 2D-array dimension".to_string(),
        });
    }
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
pub(super) fn validate_color_format(
    view: &NativeTextureView,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    let format = capabilities
        .formats
        .iter()
        .find(|candidate| candidate.format == view.format)
        .ok_or_else(|| RhiError::InvalidDescriptor {
            object: "render pass",
            reason: "color attachment format is unavailable".to_string(),
        })?;
    if !format
        .allowed_usages
        .contains(TextureUsages::RENDER_ATTACHMENT)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "render pass",
            reason: "color attachment format is not color-renderable".to_string(),
        });
    }
    Ok(())
}
pub(super) type AttachmentExtent = (u32, u32, u32, u32);
pub(super) fn merge_extent(
    current: Option<AttachmentExtent>,
    view: &NativeTextureView,
) -> RhiResult<Option<AttachmentExtent>> {
    let extent = view.extent();
    let value = (
        extent.width,
        extent.height,
        view.texture_descriptor.sample_count,
        view.array_layer_count,
    );
    merge_attachment_tuple(current, value)
}
fn merge_attachment_tuple(
    current: Option<AttachmentExtent>,
    value: AttachmentExtent,
) -> RhiResult<Option<AttachmentExtent>> {
    if current.is_some_and(|current| current != value) {
        Err(RhiError::InvalidDescriptor {
            object: "render pass",
            reason: "attachments have different extents, sample counts, or layer counts"
                .to_string(),
        })
    } else {
        Ok(Some(value))
    }
}
pub(super) fn register_attachment(
    view: &NativeTextureView,
    used: &mut HashSet<(u64, u32, u32)>,
) -> RhiResult<()> {
    for layer in view.base_array_layer..view.base_array_layer.saturating_add(view.array_layer_count)
    {
        let key = (view.texture.to_bits(), view.base_mip_level, layer);
        if !used.insert(key) {
            return Err(RhiError::InvalidDescriptor {
                object: "render pass",
                reason: "render attachment subresources overlap".to_string(),
            });
        }
    }
    Ok(())
}
pub(super) fn validate_multiview(
    mask: Option<u32>,
    layers: u32,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    match mask {
        None if layers == 1 => Ok(()),
        None => Err(RhiError::InvalidDescriptor {
            object: "render pass",
            reason: "array-layer render attachments require multiview".to_string(),
        }),
        Some(mask) => {
            if !capabilities.features.contains(GraphicsFeatures::MULTIVIEW) {
                return Err(RhiError::RequiredFeatureMissing {
                    feature: "MULTIVIEW",
                });
            }
            let expected =
                full_multiview_mask(layers).ok_or_else(|| RhiError::InvalidDescriptor {
                    object: "render pass",
                    reason: "render attachment layer count is invalid for multiview".to_string(),
                })?;
            if mask != expected || layers > capabilities.limits.max_multiview_view_count {
                return Err(RhiError::InvalidDescriptor {
                    object: "render pass",
                    reason:
                        "multiview mask must select every attachment layer within the device limit"
                            .to_string(),
                });
            }
            Ok(())
        }
    }
}
fn full_multiview_mask(layers: u32) -> Option<u32> {
    match layers {
        0 => None,
        32 => Some(u32::MAX),
        1..=31 => Some((1u32 << layers) - 1),
        _ => None,
    }
}
pub(super) fn validate_resolve(
    source: &NativeTextureView,
    resolve: Option<&NativeTextureView>,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if let Some(resolve) = resolve {
        require_attachment(resolve, false)?;
        validate_color_format(resolve, capabilities)?;
        let format_supports_resolve = capabilities.formats.iter().any(|format| {
            format.format == resolve.format
                && format
                    .features
                    .contains(TextureFormatFeatures::MULTISAMPLE_RESOLVE)
        });
        if source.texture_descriptor.sample_count <= 1
            || resolve.texture_descriptor.sample_count != 1
            || source.format != resolve.format
            || source.extent() != resolve.extent()
            || source.array_layer_count != resolve.array_layer_count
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
pub(super) fn validate_color_clear(ops: AttachmentOps<Color>) -> RhiResult<()> {
    if let LoadOp::Clear(color) = ops.load {
        if ![color.r, color.g, color.b, color.a]
            .into_iter()
            .all(f64::is_finite)
        {
            return Err(RhiError::InvalidDescriptor {
                object: "render pass",
                reason: "color clear values must be finite".to_string(),
            });
        }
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
        if let LoadOp::Clear(value) = ops.load {
            validate_depth_clear(value)?;
        }
        validate_transient_ops(view.texture_descriptor.memory, ops, "depth attachment")?;
    }
    if let Some(ops) = attachment.stencil_ops {
        validate_transient_ops(view.texture_descriptor.memory, ops, "stencil attachment")?;
    }
    Ok(())
}
fn validate_depth_clear(value: f32) -> RhiResult<()> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        Err(RhiError::InvalidDescriptor {
            object: "render pass",
            reason: "depth clear value must be finite and between zero and one".to_string(),
        })
    } else {
        Ok(())
    }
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
    fn full_multiview_mask_selects_every_supported_layer() {
        assert_eq!(full_multiview_mask(1), Some(1));
        assert_eq!(full_multiview_mask(4), Some(0b1111));
        assert_eq!(full_multiview_mask(32), Some(u32::MAX));
        assert_eq!(full_multiview_mask(33), None);
    }

    #[test]
    fn merged_attachments_require_matching_layer_counts() {
        let merged = merge_attachment_tuple(None, (640, 480, 4, 2)).unwrap();
        assert_eq!(
            merge_attachment_tuple(merged, (640, 480, 4, 2)).unwrap(),
            merged
        );
        assert!(merge_attachment_tuple(merged, (640, 480, 4, 3)).is_err());
    }

    #[test]
    fn depth_clear_requires_a_finite_unit_range() {
        for value in [0.0, 1.0] {
            assert!(validate_depth_clear(value).is_ok());
        }
        for value in [-0.1, 1.1, f32::NAN] {
            assert!(validate_depth_clear(value).is_err());
        }
    }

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
