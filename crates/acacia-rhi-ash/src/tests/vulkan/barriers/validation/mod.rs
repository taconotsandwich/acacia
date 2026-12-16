use acacia_rhi::{
    AccessPlan, BindGroupHandle, BufferAccess, BufferHandle, BufferRange, BufferUse, CommandPacket, CommandPosition,
    CommandSite, CommandValidationError, FrameOperation, ObjectKind, OrderedSubmission, RenderCommand,
    RenderPassDescriptor, RenderPassPacket, RenderPipelineHandle, RhiError, TextureAccess, TextureAspect,
    TextureHandle, TextureSubresourceRange, TextureUse,
};

use super::validate_render_pass_hazards;

#[test]
fn rejects_storage_hazard_between_draws_with_resource_and_command_indices() {
    let write_pipeline = RenderPipelineHandle::from_parts(1, 1).unwrap();
    let read_pipeline = RenderPipelineHandle::from_parts(2, 1).unwrap();
    let write_group = BindGroupHandle::from_parts(3, 1).unwrap();
    let read_group = BindGroupHandle::from_parts(4, 1).unwrap();
    let submission = OrderedSubmission {
        label: None,
        packets: vec![CommandPacket {
            label: None,
            operations: vec![FrameOperation::Render(RenderPassPacket {
                descriptor: RenderPassDescriptor {
                    label: None,
                    color_attachments: Vec::new(),
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                },
                commands: vec![
                    RenderCommand::SetPipeline(write_pipeline),
                    RenderCommand::SetBindGroup {
                        index: 0,
                        bind_group: write_group,
                        dynamic_offsets: Vec::new(),
                    },
                    RenderCommand::SetStencilReference(0),
                    RenderCommand::Draw {
                        vertices: 0..3,
                        instances: 0..1,
                    },
                    RenderCommand::SetPipeline(read_pipeline),
                    RenderCommand::SetBindGroup {
                        index: 0,
                        bind_group: read_group,
                        dynamic_offsets: Vec::new(),
                    },
                    RenderCommand::SetStencilReference(0),
                    RenderCommand::Draw {
                        vertices: 0..3,
                        instances: 0..1,
                    },
                ],
            })],
        }],
    };
    let buffer = BufferHandle::from_parts(9, 1).unwrap();
    let plan = AccessPlan {
        buffers: vec![
            BufferAccess {
                position: CommandPosition {
                    operation: 0,
                    site: CommandSite::Command(3),
                },
                buffer,
                range: BufferRange {
                    offset: 0,
                    size: Some(64),
                },
                usage: BufferUse::StorageReadWrite,
            },
            BufferAccess {
                position: CommandPosition {
                    operation: 0,
                    site: CommandSite::Command(7),
                },
                buffer,
                range: BufferRange {
                    offset: 0,
                    size: Some(64),
                },
                usage: BufferUse::StorageRead,
            },
        ],
        textures: Vec::new(),
    };

    match validate_render_pass_hazards(&submission, &plan).unwrap_err() {
        RhiError::InvalidCommand {
            operation,
            command,
            pass,
            reason,
        } => {
            assert_eq!(operation, 0);
            assert_eq!(command, Some(7));
            assert_eq!(pass, None);
            assert_eq!(
                reason,
                CommandValidationError::InPassSynchronizationHazard {
                    kind: ObjectKind::Buffer,
                    handle_bits: buffer.value(),
                    previous_command: 3,
                    command: 7,
                }
            );
        }
        other => panic!("expected InvalidCommand, got {other:?}"),
    }
}

#[test]
fn texture_aspect_hazards_collide_for_planes_and_separate_only_depth_from_stencil() {
    let submission = OrderedSubmission {
        label: None,
        packets: vec![CommandPacket {
            label: None,
            operations: vec![FrameOperation::Render(RenderPassPacket {
                descriptor: RenderPassDescriptor {
                    label: None,
                    color_attachments: Vec::new(),
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                },
                commands: vec![
                    RenderCommand::SetStencilReference(0),
                    RenderCommand::Draw {
                        vertices: 0..3,
                        instances: 0..1,
                    },
                    RenderCommand::SetStencilReference(0),
                    RenderCommand::Draw {
                        vertices: 0..3,
                        instances: 0..1,
                    },
                ],
            })],
        }],
    };
    let texture = TextureHandle::from_parts(7, 1).unwrap();
    let range = TextureSubresourceRange {
        base_mip_level: 0,
        mip_level_count: 1,
        base_array_layer: 0,
        array_layer_count: 1,
    };
    let check_pair = |previous_aspect, current_aspect| {
        let plan = AccessPlan {
            buffers: Vec::new(),
            textures: vec![
                TextureAccess {
                    position: CommandPosition {
                        operation: 0,
                        site: CommandSite::Command(1),
                    },
                    texture,
                    range,
                    aspect: previous_aspect,
                    usage: TextureUse::StorageReadWrite,
                },
                TextureAccess {
                    position: CommandPosition {
                        operation: 0,
                        site: CommandSite::Command(3),
                    },
                    texture,
                    range,
                    aspect: current_aspect,
                    usage: TextureUse::SampledRead,
                },
            ],
        };
        validate_render_pass_hazards(&submission, &plan)
    };

    assert!(check_pair(TextureAspect::Plane0, TextureAspect::Plane1).is_err());
    assert!(check_pair(TextureAspect::All, TextureAspect::DepthOnly).is_err());
    assert!(check_pair(TextureAspect::DepthOnly, TextureAspect::All).is_err());
    assert!(check_pair(TextureAspect::DepthOnly, TextureAspect::DepthOnly).is_err());
    assert!(check_pair(TextureAspect::DepthOnly, TextureAspect::StencilOnly).is_ok());
}
