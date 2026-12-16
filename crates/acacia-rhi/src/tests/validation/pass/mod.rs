use std::sync::Arc;

use crate::{
    AttachmentOps, Color, ColorAttachment, CommandPacket, CommandValidationError, ComputeCommand, ComputePassPacket,
    DepthStencilAttachment, DescriptorValidationError, Extent3d, FrameOperation, GraphicsCapabilities,
    GraphicsFeatures, GraphicsLimits, LoadOp, MemoryIntent, OrderedSubmission, QueryType, RenderCommand,
    RenderPassDescriptor, RenderPassPacket, RhiError, StoreOp, TextureAspect, TextureDescriptor, TextureDimension,
    TextureFormat, TextureFormatCapabilities, TextureFormatFeatures, TextureHandle, TextureUsages,
    TextureViewDescriptor, TextureViewDimension, TextureViewHandle, TransferPacket, UsageMismatchError,
};

use super::{
    ResolvedTextureView, TextureSubresourceRange, test_support::TestResolver, validate_render_pass_attachments,
};

fn capabilities() -> GraphicsCapabilities {
    GraphicsCapabilities {
        features: GraphicsFeatures::empty(),
        limits: GraphicsLimits::default(),
        formats: [
            TextureFormat::Rgba8Unorm,
            TextureFormat::Depth32Float,
            TextureFormat::Depth32FloatStencil8,
        ]
        .into_iter()
        .map(|format| TextureFormatCapabilities {
            format,
            allowed_usages: TextureUsages::RENDER_ATTACHMENT,
            features: if format == TextureFormat::Rgba8Unorm {
                TextureFormatFeatures::MULTISAMPLE_RESOLVE
            } else {
                TextureFormatFeatures::empty()
            },
        })
        .collect(),
        timestamp_period_picoseconds: crate::Fact::unavailable(),
    }
}

fn texture(format: TextureFormat, layers: u32, sample_count: u32) -> TextureDescriptor {
    TextureDescriptor {
        label: Some("attachment texture".into()),
        size: Extent3d {
            width: 8,
            height: 8,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT,
        memory: MemoryIntent::GpuOnly,
        view_formats: Vec::new(),
    }
}

fn register_view(
    resolver: &mut TestResolver,
    texture: TextureHandle,
    format: TextureFormat,
    layers: u32,
    mip_levels: u32,
) -> TextureViewHandle {
    let dimension = if layers == 1 {
        TextureViewDimension::D2
    } else {
        TextureViewDimension::D2Array
    };
    resolver.add_texture_view(ResolvedTextureView {
        texture,
        descriptor: Arc::new(TextureViewDescriptor {
            label: Some("attachment view".into()),
            format: Some(format),
            dimension: Some(dimension),
            aspect: TextureAspect::All,
            base_mip_level: 0,
            mip_level_count: Some(mip_levels),
            base_array_layer: 0,
            array_layer_count: Some(layers),
        }),
        format,
        dimension,
        aspect: TextureAspect::All,
        range: TextureSubresourceRange {
            base_mip_level: 0,
            mip_level_count: mip_levels,
            base_array_layer: 0,
            array_layer_count: layers,
        },
        extent: Extent3d {
            width: 8,
            height: 8,
            depth_or_array_layers: layers,
        },
    })
}

fn add_view(
    resolver: &mut TestResolver,
    descriptor: TextureDescriptor,
    format: TextureFormat,
    layers: u32,
    mip_levels: u32,
) -> TextureViewHandle {
    let texture = resolver.add_texture(descriptor);
    register_view(resolver, texture, format, layers, mip_levels)
}

fn color_attachment(view: TextureViewHandle) -> ColorAttachment {
    ColorAttachment {
        view,
        resolve_target: None,
        ops: AttachmentOps {
            load: LoadOp::Clear(Color::TRANSPARENT),
            store: StoreOp::Store,
        },
    }
}

fn render_pass(
    colors: Vec<Option<ColorAttachment>>,
    depth_stencil: Option<DepthStencilAttachment>,
) -> RenderPassDescriptor {
    RenderPassDescriptor {
        label: None,
        color_attachments: colors,
        depth_stencil_attachment: depth_stencil,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    }
}

fn valid_color_pass() -> (RenderPassDescriptor, TestResolver) {
    let mut resolver = TestResolver::new();
    let view = add_view(
        &mut resolver,
        texture(TextureFormat::Rgba8Unorm, 1, 1),
        TextureFormat::Rgba8Unorm,
        1,
        1,
    );
    (render_pass(vec![Some(color_attachment(view))], None), resolver)
}

fn assert_descriptor_error<T>(result: Result<T, RhiError>, expected: DescriptorValidationError) {
    match result {
        Err(RhiError::InvalidDescriptor { object, reason }) => {
            assert_eq!(object, "render pass");
            assert_eq!(reason, expected);
        }
        Err(other) => panic!("expected render-pass descriptor error, got {other}"),
        Ok(_) => panic!("expected render-pass descriptor error"),
    }
}

fn assert_usage_error<T>(result: Result<T, RhiError>, expected: UsageMismatchError) {
    match result {
        Err(RhiError::UsageMismatch { reason }) => assert_eq!(reason, expected),
        Err(other) => panic!("expected usage error, got {other}"),
        Ok(_) => panic!("expected usage error"),
    }
}

fn assert_command_error(result: Result<(), RhiError>, expected: CommandValidationError) {
    match result {
        Err(RhiError::InvalidCommand { reason, .. }) => assert_eq!(reason, expected),
        Err(other) => panic!("expected command error, got {other}"),
        Ok(()) => panic!("expected command error"),
    }
}

fn validate_commands(
    descriptor: RenderPassDescriptor,
    commands: Vec<RenderCommand>,
    capabilities: &GraphicsCapabilities,
    resolver: &TestResolver,
) -> Result<(), RhiError> {
    CommandPacket {
        label: None,
        operations: vec![FrameOperation::Render(RenderPassPacket { descriptor, commands })],
    }
    .validate(capabilities, resolver)
}

#[test]
fn dispatch_requires_a_pipeline() {
    let frame = CommandPacket {
        label: None,
        operations: vec![FrameOperation::Compute(ComputePassPacket {
            label: None,
            timestamp_writes: None,
            commands: vec![ComputeCommand::DispatchWorkgroups([1, 1, 1])],
        })],
    };
    assert!(frame.validate(&capabilities(), &TestResolver::new()).is_err());
}

#[test]
fn ordered_submission_keeps_packet_boundaries_and_global_operation_indices() {
    let submission = OrderedSubmission {
        label: Some("ordered".to_string()),
        packets: vec![
            CommandPacket {
                label: Some("first".to_string()),
                operations: vec![FrameOperation::Transfer(TransferPacket {
                    label: None,
                    commands: Vec::new(),
                })],
            },
            CommandPacket {
                label: Some("second".to_string()),
                operations: vec![FrameOperation::Compute(ComputePassPacket {
                    label: None,
                    timestamp_writes: None,
                    commands: vec![ComputeCommand::DispatchWorkgroups([1, 1, 1])],
                })],
            },
        ],
    };
    let result = submission.validate(&capabilities(), &TestResolver::new());
    assert!(matches!(
        result,
        Err(RhiError::InvalidCommand {
            operation: 1,
            command: Some(0),
            ..
        })
    ));
}

#[test]
fn non_finite_color_clear_is_rejected() {
    let (mut descriptor, resolver) = valid_color_pass();
    if let Some(Some(attachment)) = descriptor.color_attachments.get_mut(0) {
        attachment.ops.load = LoadOp::Clear(Color {
            r: f64::NAN,
            ..Color::BLACK
        });
    }
    assert_descriptor_error(
        validate_render_pass_attachments(&descriptor, &capabilities(), &resolver),
        DescriptorValidationError::NonFiniteColorClear,
    );
}

#[test]
fn depth_clear_outside_zero_to_one_is_rejected() {
    let mut resolver = TestResolver::new();
    let view = add_view(
        &mut resolver,
        texture(TextureFormat::Depth32Float, 1, 1),
        TextureFormat::Depth32Float,
        1,
        1,
    );
    for value in [-0.1f32, 1.1, f32::NAN] {
        let descriptor = render_pass(
            Vec::new(),
            Some(DepthStencilAttachment {
                view,
                depth_ops: Some(AttachmentOps {
                    load: LoadOp::Clear(value),
                    store: StoreOp::Store,
                }),
                stencil_ops: None,
            }),
        );
        let result = validate_render_pass_attachments(&descriptor, &capabilities(), &resolver);
        if value.is_nan() {
            assert!(matches!(
                result,
                Err(RhiError::InvalidDescriptor {
                    object: "render pass",
                    reason: DescriptorValidationError::InvalidDepthClearValue { value },
                }) if value.is_nan()
            ));
        } else {
            assert_descriptor_error(result, DescriptorValidationError::InvalidDepthClearValue { value });
        }
    }
}

#[test]
fn stencil_operations_need_a_view_with_a_stencil_aspect() {
    let mut resolver = TestResolver::new();
    let stencil_ops = Some(AttachmentOps {
        load: LoadOp::Clear(0),
        store: StoreOp::Store,
    });
    let depth_only = add_view(
        &mut resolver,
        texture(TextureFormat::Depth32Float, 1, 1),
        TextureFormat::Depth32Float,
        1,
        1,
    );
    let depth_stencil = add_view(
        &mut resolver,
        texture(TextureFormat::Depth32FloatStencil8, 1, 1),
        TextureFormat::Depth32FloatStencil8,
        1,
        1,
    );
    let pass = |view| {
        render_pass(
            Vec::new(),
            Some(DepthStencilAttachment {
                view,
                depth_ops: None,
                stencil_ops,
            }),
        )
    };
    validate_render_pass_attachments(&pass(depth_stencil), &capabilities(), &resolver)
        .expect("a depth-stencil view takes stencil operations");
    assert_descriptor_error(
        validate_render_pass_attachments(&pass(depth_only), &capabilities(), &resolver),
        DescriptorValidationError::DepthStencilOpsTargetAbsentAspect {
            format: TextureFormat::Depth32Float,
            aspect: TextureAspect::All,
        },
    );
}

#[test]
fn attachment_view_with_two_mip_levels_is_rejected() {
    let mut resolver = TestResolver::new();
    let mut descriptor = texture(TextureFormat::Rgba8Unorm, 1, 1);
    descriptor.mip_level_count = 2;
    let view = add_view(&mut resolver, descriptor, TextureFormat::Rgba8Unorm, 1, 2);
    let pass = render_pass(vec![Some(color_attachment(view))], None);
    assert_descriptor_error(
        validate_render_pass_attachments(&pass, &capabilities(), &resolver),
        DescriptorValidationError::AttachmentViewNotSingleMip {
            attachment: "color attachment",
            mip_level_count: 2,
        },
    );
}

#[test]
fn render_attachment_texture_usage_is_required() {
    let mut resolver = TestResolver::new();
    let mut descriptor = texture(TextureFormat::Rgba8Unorm, 1, 1);
    descriptor.usage = TextureUsages::TEXTURE_BINDING;
    let view = add_view(&mut resolver, descriptor, TextureFormat::Rgba8Unorm, 1, 1);
    let pass = render_pass(vec![Some(color_attachment(view))], None);
    assert_usage_error(
        validate_render_pass_attachments(&pass, &capabilities(), &resolver),
        UsageMismatchError::AttachmentMissingRenderUsage {
            attachment: "color attachment",
            actual: TextureUsages::TEXTURE_BINDING,
        },
    );
}

#[test]
fn render_attachments_require_matching_layer_counts() {
    let mut resolver = TestResolver::new();
    let first = add_view(
        &mut resolver,
        texture(TextureFormat::Rgba8Unorm, 2, 1),
        TextureFormat::Rgba8Unorm,
        2,
        1,
    );
    let second = add_view(
        &mut resolver,
        texture(TextureFormat::Rgba8Unorm, 3, 1),
        TextureFormat::Rgba8Unorm,
        3,
        1,
    );
    let descriptor = render_pass(
        vec![Some(color_attachment(first)), Some(color_attachment(second))],
        None,
    );
    assert_descriptor_error(
        validate_render_pass_attachments(&descriptor, &capabilities(), &resolver),
        DescriptorValidationError::RenderAttachmentGeometryMismatch {
            expected_extent: [8, 8],
            actual_extent: [8, 8],
            expected_samples: 1,
            actual_samples: 1,
            expected_layers: 2,
            actual_layers: 3,
        },
    );
}

#[test]
fn color_and_depth_attachment_subresources_must_not_overlap() {
    let mut resolver = TestResolver::new();
    let texture = resolver.add_texture(texture(TextureFormat::Rgba8Unorm, 1, 1));
    let color = register_view(&mut resolver, texture, TextureFormat::Rgba8Unorm, 1, 1);
    let depth = register_view(&mut resolver, texture, TextureFormat::Depth32Float, 1, 1);
    let descriptor = render_pass(
        vec![Some(color_attachment(color))],
        Some(DepthStencilAttachment {
            view: depth,
            depth_ops: Some(AttachmentOps {
                load: LoadOp::Clear(1.0),
                store: StoreOp::Store,
            }),
            stencil_ops: None,
        }),
    );
    assert_descriptor_error(
        validate_render_pass_attachments(&descriptor, &capabilities(), &resolver),
        DescriptorValidationError::OverlappingRenderAttachments {
            mip_level: 0,
            array_layer: 0,
        },
    );
}

#[test]
fn resolve_target_layer_count_must_match_source() {
    let mut resolver = TestResolver::new();
    let source = add_view(
        &mut resolver,
        texture(TextureFormat::Rgba8Unorm, 2, 4),
        TextureFormat::Rgba8Unorm,
        2,
        1,
    );
    let resolve = add_view(
        &mut resolver,
        texture(TextureFormat::Rgba8Unorm, 1, 1),
        TextureFormat::Rgba8Unorm,
        1,
        1,
    );
    let mut attachment = color_attachment(source);
    attachment.resolve_target = Some(resolve);
    let descriptor = render_pass(vec![Some(attachment)], None);
    assert_descriptor_error(
        validate_render_pass_attachments(&descriptor, &capabilities(), &resolver),
        DescriptorValidationError::IncompatibleResolveAttachment {
            source_format: TextureFormat::Rgba8Unorm,
            destination_format: TextureFormat::Rgba8Unorm,
            source_samples: 4,
            destination_samples: 1,
        },
    );
}

#[test]
fn depth_stencil_attachment_requires_operations() {
    let mut resolver = TestResolver::new();
    let view = add_view(
        &mut resolver,
        texture(TextureFormat::Depth32Float, 1, 1),
        TextureFormat::Depth32Float,
        1,
        1,
    );
    let descriptor = render_pass(
        Vec::new(),
        Some(DepthStencilAttachment {
            view,
            depth_ops: None,
            stencil_ops: None,
        }),
    );
    assert_descriptor_error(
        validate_render_pass_attachments(&descriptor, &capabilities(), &resolver),
        DescriptorValidationError::DepthStencilAttachmentHasNoOps,
    );
}

#[test]
fn render_pass_requires_at_least_one_attachment() {
    assert_descriptor_error(
        validate_render_pass_attachments(&render_pass(Vec::new(), None), &capabilities(), &TestResolver::new()),
        DescriptorValidationError::RenderPassHasNoAttachments,
    );
}

#[test]
fn multiview_mask_must_cover_every_attachment_layer() {
    let mut capabilities = capabilities();
    capabilities.features |= GraphicsFeatures::MULTIVIEW;
    capabilities.limits.max_multiview_view_count = 2;
    let mut resolver = TestResolver::new();
    let view = add_view(
        &mut resolver,
        texture(TextureFormat::Rgba8Unorm, 2, 1),
        TextureFormat::Rgba8Unorm,
        2,
        1,
    );
    let mut descriptor = render_pass(vec![Some(color_attachment(view))], None);
    descriptor.multiview_mask = Some(1);
    assert_descriptor_error(
        validate_render_pass_attachments(&descriptor, &capabilities, &resolver),
        DescriptorValidationError::InvalidMultiviewMaskForLayers {
            mask: 1,
            expected: 3,
            layers: 2,
            max_views: 2,
        },
    );
}

#[test]
fn array_layer_attachments_require_multiview_mask() {
    let mut resolver = TestResolver::new();
    let view = add_view(
        &mut resolver,
        texture(TextureFormat::Rgba8Unorm, 2, 1),
        TextureFormat::Rgba8Unorm,
        2,
        1,
    );
    let descriptor = render_pass(vec![Some(color_attachment(view))], None);
    assert_descriptor_error(
        validate_render_pass_attachments(&descriptor, &capabilities(), &resolver),
        DescriptorValidationError::ArrayAttachmentRequiresMultiview { layers: 2 },
    );
}

#[test]
fn transient_attachment_requires_clear_load() {
    let mut resolver = TestResolver::new();
    let mut texture = texture(TextureFormat::Rgba8Unorm, 1, 1);
    texture.memory = MemoryIntent::TransientAttachment;
    let view = add_view(&mut resolver, texture, TextureFormat::Rgba8Unorm, 1, 1);
    let mut attachment = color_attachment(view);
    attachment.ops = AttachmentOps {
        load: LoadOp::Load,
        store: StoreOp::Discard,
    };
    let descriptor = render_pass(vec![Some(attachment)], None);
    assert_usage_error(
        validate_render_pass_attachments(&descriptor, &capabilities(), &resolver),
        UsageMismatchError::TransientAttachmentInvalidOps {
            attachment: "color attachment",
        },
    );
}

#[test]
fn transient_attachment_requires_discard_store() {
    let mut resolver = TestResolver::new();
    let mut texture = texture(TextureFormat::Rgba8Unorm, 1, 1);
    texture.memory = MemoryIntent::TransientAttachment;
    let view = add_view(&mut resolver, texture, TextureFormat::Rgba8Unorm, 1, 1);
    let descriptor = render_pass(vec![Some(color_attachment(view))], None);
    assert_usage_error(
        validate_render_pass_attachments(&descriptor, &capabilities(), &resolver),
        UsageMismatchError::TransientAttachmentInvalidOps {
            attachment: "color attachment",
        },
    );
}

#[test]
fn transient_depth_stencil_attachment_cannot_leave_selected_aspect_read_only() {
    let mut resolver = TestResolver::new();
    let mut texture = texture(TextureFormat::Depth32FloatStencil8, 1, 1);
    texture.memory = MemoryIntent::TransientAttachment;
    let view = add_view(&mut resolver, texture, TextureFormat::Depth32FloatStencil8, 1, 1);
    let descriptor = render_pass(
        Vec::new(),
        Some(DepthStencilAttachment {
            view,
            depth_ops: Some(AttachmentOps {
                load: LoadOp::Clear(1.0),
                store: StoreOp::Discard,
            }),
            stencil_ops: None,
        }),
    );
    assert_usage_error(
        validate_render_pass_attachments(&descriptor, &capabilities(), &resolver),
        UsageMismatchError::TransientDepthStencilReadOnlyAspect,
    );
}

#[test]
fn transient_attachment_cannot_be_resolve_target() {
    let mut resolver = TestResolver::new();
    let source = add_view(
        &mut resolver,
        texture(TextureFormat::Rgba8Unorm, 1, 4),
        TextureFormat::Rgba8Unorm,
        1,
        1,
    );
    let mut resolve_texture = texture(TextureFormat::Rgba8Unorm, 1, 1);
    resolve_texture.memory = MemoryIntent::TransientAttachment;
    let resolve = add_view(&mut resolver, resolve_texture, TextureFormat::Rgba8Unorm, 1, 1);
    let mut attachment = color_attachment(source);
    attachment.resolve_target = Some(resolve);
    let descriptor = render_pass(vec![Some(attachment)], None);
    assert_usage_error(
        validate_render_pass_attachments(&descriptor, &capabilities(), &resolver),
        UsageMismatchError::TransientResolveTarget,
    );
}

#[test]
fn multiview_layer_count_cannot_exceed_mask_width() {
    let mut capabilities = capabilities();
    capabilities.features |= GraphicsFeatures::MULTIVIEW;
    capabilities.limits.max_multiview_view_count = 33;
    let mut resolver = TestResolver::new();
    let view = add_view(
        &mut resolver,
        texture(TextureFormat::Rgba8Unorm, 33, 1),
        TextureFormat::Rgba8Unorm,
        33,
        1,
    );
    let mut descriptor = render_pass(vec![Some(color_attachment(view))], None);
    descriptor.multiview_mask = Some(u32::MAX);
    assert_descriptor_error(
        validate_render_pass_attachments(&descriptor, &capabilities, &resolver),
        DescriptorValidationError::InvalidMultiviewLayerCount { layers: 33 },
    );
}

#[test]
fn begin_occlusion_query_requires_query_set() {
    let (descriptor, resolver) = valid_color_pass();
    assert_command_error(
        validate_commands(
            descriptor,
            vec![RenderCommand::BeginOcclusionQuery(0)],
            &capabilities(),
            &resolver,
        ),
        CommandValidationError::MissingOcclusionQuerySet,
    );
}

#[test]
fn occlusion_query_index_must_be_in_range() {
    let (mut descriptor, mut resolver) = valid_color_pass();
    descriptor.occlusion_query_set = Some(resolver.add_query_set(QueryType::Occlusion, 1));
    assert_command_error(
        validate_commands(
            descriptor,
            vec![RenderCommand::BeginOcclusionQuery(1), RenderCommand::EndOcclusionQuery],
            &capabilities(),
            &resolver,
        ),
        CommandValidationError::OcclusionQueryOutOfBounds { index: 1, count: 1 },
    );
}

#[test]
fn occlusion_query_set_must_have_occlusion_type() {
    let (mut descriptor, mut resolver) = valid_color_pass();
    descriptor.occlusion_query_set = Some(resolver.add_query_set(QueryType::Timestamp, 1));
    assert_command_error(
        validate_commands(
            descriptor,
            vec![RenderCommand::BeginOcclusionQuery(0), RenderCommand::EndOcclusionQuery],
            &capabilities(),
            &resolver,
        ),
        CommandValidationError::InvalidOcclusionQuerySetType {
            actual: QueryType::Timestamp,
        },
    );
}

#[test]
fn failing_labeled_render_pass_records_pass_name_as_a_field() {
    let (mut descriptor, resolver) = valid_color_pass();
    descriptor.label = Some("shadow_pass".to_owned());
    let error = validate_commands(
        descriptor,
        vec![RenderCommand::BeginOcclusionQuery(0)],
        &capabilities(),
        &resolver,
    )
    .unwrap_err();
    match error {
        RhiError::InvalidCommand {
            operation,
            command,
            pass,
            reason,
        } => {
            assert_eq!(operation, 0);
            assert_eq!(command, Some(0));
            assert_eq!(pass.as_deref(), Some("shadow_pass"));
            assert_eq!(reason, CommandValidationError::MissingOcclusionQuerySet);
        }
        other => panic!("expected InvalidCommand, got {other:?}"),
    }
}
