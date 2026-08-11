use acacia_rhi::{
    Color, ColorAttachment, DepthStencilAttachment, Face, FrontFace, IndexFormat, LoadOp,
    PrimitiveTopology, RenderPipelineDescriptor, RhiError, RhiResult, StoreOp, VertexBufferLayout,
    VERTEX_BUFFER_OFFSET_ALIGNMENT,
};
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLCullMode, MTLDepthClipMode, MTLIndexType, MTLLoadAction, MTLPrimitiveType,
    MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLStoreAction, MTLWinding,
};

use super::{
    bindings::{bind_render_resources, validate_bound_groups, BoundGroup},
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
    validate_bound_groups(
        &pipeline.descriptor.bind_group_layouts,
        &pipeline.binding_requirements,
        groups,
    )?;
    let bound: Vec<bool> = (0..pipeline.vertex_buffer_slots.len())
        .map(|slot| vertex_buffers.get(slot).is_some_and(Option::is_some))
        .collect();
    validate_vertex_slots(&pipeline.descriptor.vertex.buffers, &bound)?;
    let immediate_data = &immediate_data[..pipeline.descriptor.immediate_data_size as usize];
    bind_render_resources(encoder, &pipeline.vertex_abi, groups, immediate_data)?;
    if let Some(abi) = &pipeline.fragment_abi {
        bind_render_resources(encoder, abi, groups, immediate_data)?;
    }
    for (logical_slot, native_slot) in pipeline.vertex_buffer_slots.iter().enumerate() {
        let Some(binding) = vertex_buffers.get(logical_slot).and_then(Option::as_ref) else {
            continue;
        };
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
    pipeline: &RenderPipelineDescriptor,
    pass: &PassSignature,
) -> Result<(), String> {
    let color_formats = pipeline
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
        || pipeline.depth_stencil.map(|value| value.format)
            != pass.depth_stencil.map(|(format, _)| format)
        || pass
            .colors
            .iter()
            .flatten()
            .any(|(_, samples)| *samples != pipeline.multisample.count)
        || pass
            .depth_stencil
            .is_some_and(|(_, samples)| samples != pipeline.multisample.count)
        // wgpu already compared the multiview mask here.
        || pipeline.multiview_mask != pass.multiview_mask
    {
        Err(
            "render pipeline attachment formats, sample count, or multiview mask do not match \
             the pass"
                .to_string(),
        )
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
        .ok_or_else(|| invalid(operation, command, "command requires an active pipeline"))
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
// The rules below were enforced by acacia-rhi-wgpu only; this backend passed
// the values straight to the encoder. They now agree.

pub(super) fn validate_viewport(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    min_depth: f32,
    max_depth: f32,
    max_dimension: u32,
) -> RhiResult<()> {
    let max_size = max_dimension as f32;
    let max_position = max_size * 2.0;
    if ![x, y, width, height, min_depth, max_depth]
        .into_iter()
        .all(f32::is_finite)
        || width < 0.0
        || height < 0.0
        || width > max_size
        || height > max_size
        || x < -max_position
        || y < -max_position
        || x + width > max_position - 1.0
        || y + height > max_position - 1.0
        || !(0.0..=1.0).contains(&min_depth)
        || !(min_depth..=1.0).contains(&max_depth)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "render pass",
            reason: "viewport dimensions or depth range are invalid".to_string(),
        });
    }
    Ok(())
}

pub(super) fn validate_scissor(
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    extent: [u32; 2],
) -> RhiResult<()> {
    if x.checked_add(width).is_none_or(|end| end > extent[0])
        || y.checked_add(height).is_none_or(|end| end > extent[1])
    {
        return Err(RhiError::InvalidDescriptor {
            object: "render pass",
            reason: "scissor rectangle exceeds the render attachment".to_string(),
        });
    }
    Ok(())
}

pub(super) fn validate_vertex_offset(offset: u64) -> RhiResult<()> {
    if !offset.is_multiple_of(VERTEX_BUFFER_OFFSET_ALIGNMENT) {
        return Err(RhiError::InvalidDescriptor {
            object: "vertex binding",
            reason: "vertex buffer offset is not four-byte aligned".to_string(),
        });
    }
    Ok(())
}

// A layout with no attributes never reaches the shader, so wgpu does not
// require it to be bound; this backend used to require every slot.
pub(super) fn validate_vertex_slots(
    layouts: &[VertexBufferLayout],
    bound: &[bool],
) -> RhiResult<()> {
    for (slot, layout) in layouts.iter().enumerate() {
        if !layout.attributes.is_empty() && !bound.get(slot).copied().unwrap_or(false) {
            return Err(RhiError::InvalidDescriptor {
                object: "draw command",
                reason: format!("vertex buffer slot {slot} is not bound"),
            });
        }
    }
    Ok(())
}

pub(super) fn validate_blend_constant(color: Color) -> RhiResult<()> {
    if ![color.r, color.g, color.b, color.a]
        .into_iter()
        .all(f64::is_finite)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "render pass",
            reason: "blend constant components must be finite".to_string(),
        });
    }
    Ok(())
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
    use acacia_rhi::{
        ColorTargetState, ColorWrites, DepthStencilState, FragmentState, MultisampleState,
        ShaderEntryPointId, ShaderHandle, TextureFormat, VertexAttribute, VertexFormat,
        VertexState, VertexStepMode,
    };

    use super::*;

    fn pipeline_descriptor(multiview_mask: Option<u32>) -> RenderPipelineDescriptor {
        RenderPipelineDescriptor {
            label: None,
            bind_group_layouts: Vec::new(),
            immediate_data_size: 0,
            vertex: VertexState {
                shader: ShaderHandle::PLACEHOLDER,
                entry_point: ShaderEntryPointId::new(1, 1).expect("nonzero entry point"),
                buffers: Vec::new(),
                constants: Vec::new(),
            },
            primitive: Default::default(),
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth24Plus,
                depth_write_enabled: None,
                depth_compare: None,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: MultisampleState {
                count: 4,
                ..Default::default()
            },
            fragment: Some(FragmentState {
                shader: ShaderHandle::PLACEHOLDER,
                entry_point: ShaderEntryPointId::new(1, 2).expect("nonzero entry point"),
                targets: vec![Some(ColorTargetState {
                    format: TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                constants: Vec::new(),
            }),
            multiview_mask,
        }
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

    #[test]
    fn viewport_state_must_be_finite_and_within_limits() {
        // wgpu rejected invalid viewport state; Metal previously passed it directly to the encoder.
        assert!(validate_viewport(0.0, 0.0, 8.0, 8.0, 0.0, 1.0, 8).is_ok());
        assert!(validate_viewport(f32::NAN, 0.0, 8.0, 8.0, 0.0, 1.0, 8).is_err());
        assert!(validate_viewport(0.0, 0.0, 9.0, 8.0, 0.0, 1.0, 8).is_err());
        assert!(validate_viewport(0.0, 0.0, 8.0, 9.0, 0.0, 1.0, 8).is_err());
        assert!(validate_viewport(-17.0, 0.0, 8.0, 8.0, 0.0, 1.0, 8).is_err());
        assert!(validate_viewport(0.0, -17.0, 8.0, 8.0, 0.0, 1.0, 8).is_err());
        assert!(validate_viewport(8.0, 0.0, 8.0, 8.0, 0.0, 1.0, 8).is_err());
        assert!(validate_viewport(0.0, 8.0, 8.0, 8.0, 0.0, 1.0, 8).is_err());
        assert!(validate_viewport(0.0, 0.0, 8.0, 8.0, -0.1, 1.0, 8).is_err());
        assert!(validate_viewport(0.0, 0.0, 8.0, 8.0, 1.1, 1.0, 8).is_err());
        assert!(validate_viewport(0.0, 0.0, 8.0, 8.0, 0.75, 0.5, 8).is_err());
    }

    #[test]
    fn scissor_rectangles_must_fit_the_attachment() {
        // wgpu rejected out-of-bounds scissors; Metal previously passed them directly to the encoder.
        assert!(validate_scissor(0, 0, 8, 8, [8, 8]).is_ok());
        assert!(validate_scissor(1, 0, 8, 8, [8, 8]).is_err());
        assert!(validate_scissor(0, 1, 8, 8, [8, 8]).is_err());
        assert!(validate_scissor(u32::MAX, 0, 1, 1, [u32::MAX, 1]).is_err());
    }

    #[test]
    fn blend_constant_components_must_be_finite() {
        // wgpu rejected non-finite blend constants; Metal previously passed them to the encoder.
        assert!(validate_blend_constant(Color {
            r: -1.0,
            g: 0.0,
            b: 1.0,
            a: f64::MAX,
        })
        .is_ok());
        assert!(validate_blend_constant(Color {
            r: f64::NAN,
            ..Color::BLACK
        })
        .is_err());
        assert!(validate_blend_constant(Color {
            a: f64::INFINITY,
            ..Color::BLACK
        })
        .is_err());
    }

    #[test]
    fn vertex_buffer_offsets_must_be_four_byte_aligned() {
        // wgpu required four-byte alignment; Metal previously checked only buffer usage and range.
        assert!(validate_vertex_offset(0).is_ok());
        assert!(validate_vertex_offset(4).is_ok());
        assert!(validate_vertex_offset(2).is_err());
    }

    #[test]
    fn only_attributed_vertex_slots_must_be_bound() {
        // wgpu required only attributed slots; Metal previously required every declared slot.
        let layouts = [
            VertexBufferLayout {
                array_stride: 0,
                step_mode: VertexStepMode::Vertex,
                attributes: Vec::new(),
            },
            VertexBufferLayout {
                array_stride: 8,
                step_mode: VertexStepMode::Vertex,
                attributes: vec![VertexAttribute {
                    format: VertexFormat::Float32x2,
                    offset: 0,
                    shader_location: 0,
                }],
            },
        ];

        assert!(validate_vertex_slots(&layouts[..1], &[false]).is_ok());
        assert!(validate_vertex_slots(&layouts[1..], &[false]).is_err());
        assert!(validate_vertex_slots(&layouts, &[true, true]).is_ok());
    }

    #[test]
    fn pipeline_multiview_mask_must_match_the_pass() {
        // wgpu compared multiview masks; Metal previously compared only formats and sample counts.
        let pass = PassSignature {
            colors: vec![Some((TextureFormat::Rgba8Unorm, 4))],
            depth_stencil: Some((TextureFormat::Depth24Plus, 4)),
            multiview_mask: Some(0b11),
            extent: [32, 32],
        };

        assert!(validate_pipeline_signature(&pipeline_descriptor(Some(0b11)), &pass).is_ok());
        assert!(validate_pipeline_signature(&pipeline_descriptor(Some(0b01)), &pass).is_err());
    }
}
