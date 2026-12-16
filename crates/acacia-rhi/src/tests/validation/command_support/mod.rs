use std::sync::Arc;

use crate::{
    AttachmentOps, Color, ColorAttachment, ColorTargetState, ColorWrites, CommandPacket, CommandValidationError,
    ComputeCommand, ComputePassPacket, ComputePipelineDescriptor, Extent3d, Fact, FragmentState, FrameOperation,
    GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, LoadOp, MemoryIntent, RenderCommand, RenderPassDescriptor,
    RenderPassPacket, RenderPipelineDescriptor, RhiError, RhiResult, ShaderEntryPointId, ShaderHandle, StoreOp,
    TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureFormatCapabilities,
    TextureFormatFeatures, TextureUsages, TextureViewDescriptor, TextureViewDimension, TimestampWrites,
    UsageMismatchError, VertexState,
};

use super::{ResolvedTextureView, TextureSubresourceRange, test_support::TestResolver};

pub(crate) fn capabilities() -> GraphicsCapabilities {
    GraphicsCapabilities {
        features: GraphicsFeatures::TIMESTAMP_QUERY
            | GraphicsFeatures::IMMEDIATE_DATA
            | GraphicsFeatures::MULTIVIEW
            | GraphicsFeatures::MULTI_DRAW_INDIRECT
            | GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT,
        limits: GraphicsLimits {
            max_texture_dimension_2d: 8,
            max_immediate_data_size: 32,
            max_multiview_view_count: 4,
            ..GraphicsLimits::default()
        },
        formats: [TextureFormat::Rgba8Unorm, TextureFormat::Depth32Float]
            .into_iter()
            .map(|format| TextureFormatCapabilities {
                format,
                allowed_usages: TextureUsages::RENDER_ATTACHMENT,
                features: TextureFormatFeatures::empty(),
            })
            .collect(),
        timestamp_period_picoseconds: Fact::unavailable(),
    }
}

pub(crate) fn render_fixture(
    layers: u32,
    sample_count: u32,
    multiview_mask: Option<u32>,
) -> (RenderPassDescriptor, TestResolver) {
    let mut resolver = TestResolver::new();
    let texture = resolver.add_texture(TextureDescriptor {
        label: Some("command test attachment".into()),
        size: Extent3d {
            width: 8,
            height: 8,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT,
        memory: MemoryIntent::GpuOnly,
        view_formats: Vec::new(),
    });
    let dimension = if layers == 1 {
        TextureViewDimension::D2
    } else {
        TextureViewDimension::D2Array
    };
    let view = resolver.add_texture_view(ResolvedTextureView {
        texture,
        descriptor: Arc::new(TextureViewDescriptor {
            label: Some("command test attachment view".into()),
            format: Some(TextureFormat::Rgba8Unorm),
            dimension: Some(dimension),
            aspect: TextureAspect::All,
            base_mip_level: 0,
            mip_level_count: Some(1),
            base_array_layer: 0,
            array_layer_count: Some(layers),
        }),
        format: TextureFormat::Rgba8Unorm,
        dimension,
        aspect: TextureAspect::All,
        range: TextureSubresourceRange {
            base_mip_level: 0,
            mip_level_count: 1,
            base_array_layer: 0,
            array_layer_count: layers,
        },
        extent: Extent3d {
            width: 8,
            height: 8,
            depth_or_array_layers: layers,
        },
    });
    (
        RenderPassDescriptor {
            label: None,
            color_attachments: vec![Some(ColorAttachment {
                view,
                resolve_target: None,
                ops: AttachmentOps {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask,
        },
        resolver,
    )
}

pub(crate) fn render_pipeline(sample_count: u32, multiview_mask: Option<u32>) -> RenderPipelineDescriptor {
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
        depth_stencil: None,
        multisample: crate::MultisampleState {
            count: sample_count,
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

pub(crate) fn compute_pipeline() -> ComputePipelineDescriptor {
    ComputePipelineDescriptor {
        label: None,
        bind_group_layouts: Vec::new(),
        immediate_data_size: 0,
        shader: ShaderHandle::PLACEHOLDER,
        entry_point: ShaderEntryPointId::new(1, 1).expect("nonzero entry point"),
        constants: Vec::new(),
    }
}

pub(crate) fn validate_render(
    descriptor: RenderPassDescriptor,
    commands: Vec<RenderCommand>,
    capabilities: &GraphicsCapabilities,
    resolver: &TestResolver,
) -> RhiResult<()> {
    CommandPacket {
        label: None,
        operations: vec![FrameOperation::Render(RenderPassPacket { descriptor, commands })],
    }
    .validate(capabilities, resolver)
}

pub(crate) fn validate_compute(
    commands: Vec<ComputeCommand>,
    timestamp_writes: Option<TimestampWrites>,
    capabilities: &GraphicsCapabilities,
    resolver: &TestResolver,
) -> RhiResult<()> {
    CommandPacket {
        label: None,
        operations: vec![FrameOperation::Compute(ComputePassPacket {
            label: None,
            timestamp_writes,
            commands,
        })],
    }
    .validate(capabilities, resolver)
}

pub(crate) fn assert_invalid(result: RhiResult<()>, expected: CommandValidationError) {
    match result {
        Err(RhiError::InvalidCommand { reason, .. }) => assert_eq!(reason, expected),
        Err(other) => panic!("expected invalid command, got {other:?}"),
        Ok(()) => panic!("expected invalid command"),
    }
}

pub(crate) fn assert_usage(result: RhiResult<()>, expected: UsageMismatchError) {
    match result {
        Err(RhiError::UsageMismatch { reason }) => assert_eq!(reason, expected),
        Err(other) => panic!("expected usage mismatch, got {other:?}"),
        Ok(()) => panic!("expected usage mismatch"),
    }
}
