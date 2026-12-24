use acacia_rhi::{
    AccessPlan, BindGroupHandle, BufferAccess, BufferHandle, BufferRange, BufferUse, CommandPacket, CommandPosition,
    CommandSite, CommandValidationError, ComputePassPacket, FrameOperation, ObjectKind, OrderedSubmission,
    RenderCommand, RenderPassDescriptor, RenderPassPacket, RenderPipelineHandle, RhiError, TextureAccess,
    TextureAspect, TextureHandle, TextureSubresourceRange, TextureUse,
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

#[test]
fn a_write_among_many_reads_is_refused_with_the_first_read_it_disturbs() {
    let read_only = texture(1);
    let written = texture(2);
    let mut accesses = Vec::new();
    for command in 0..4 {
        accesses.push(sampled(0, command, read_only));
        accesses.push(sampled(0, command, written));
    }
    assert_eq!(texture_hazard(&[Pass::Render], &accesses), None);

    accesses.push(stored(0, 4, written));
    accesses.push(sampled(0, 5, written));

    assert_eq!(
        texture_hazard(&[Pass::Render], &accesses),
        Some((0, in_pass_hazard(ObjectKind::Texture, written.value(), 0, 4)))
    );
}

#[test]
fn reads_of_a_texture_in_two_layouts_are_refused() {
    let texture = texture(1);
    let general = TextureAccess {
        usage: TextureUse::StorageRead,
        ..sampled(0, 3, texture)
    };

    assert_eq!(
        texture_hazard(
            &[Pass::Render],
            &[sampled(0, 1, texture), sampled(0, 2, texture), general]
        ),
        Some((0, in_pass_hazard(ObjectKind::Texture, texture.value(), 1, 3)))
    );
}

#[test]
fn a_write_and_a_read_are_refused_only_between_two_commands_of_one_render_pass() {
    let shared = texture(1);
    let two_commands = [stored(1, 1, shared), sampled(1, 2, shared)];
    assert_eq!(
        texture_hazard(&[Pass::Compute, Pass::Render], &two_commands),
        Some((1, in_pass_hazard(ObjectKind::Texture, shared.value(), 1, 2)))
    );
    assert_eq!(texture_hazard(&[Pass::Render, Pass::Compute], &two_commands), None);

    let two_passes = [stored(0, 1, shared), sampled(1, 2, shared)];
    assert_eq!(texture_hazard(&[Pass::Render, Pass::Render], &two_passes), None);

    let one_command = [stored(0, 1, shared), sampled(0, 1, shared)];
    assert_eq!(texture_hazard(&[Pass::Render], &one_command), None);

    let mut at_the_beginning = stored(0, 0, shared);
    at_the_beginning.position.site = CommandSite::PassBegin;
    assert_eq!(
        texture_hazard(&[Pass::Render], &[at_the_beginning, sampled(0, 2, shared)]),
        None
    );
}

#[test]
fn a_write_and_a_read_are_refused_only_where_their_parts_of_the_resource_overlap() {
    let texture = texture(1);
    let mut second_mip = stored(0, 2, texture);
    second_mip.range.base_mip_level = 1;
    assert_eq!(
        texture_hazard(&[Pass::Render], &[sampled(0, 1, texture), second_mip]),
        None
    );

    let buffer = BufferHandle::from_parts(3, 1).unwrap();
    let access = |command, offset, usage| BufferAccess {
        position: command_position(0, command),
        buffer,
        range: BufferRange { offset, size: Some(64) },
        usage,
    };
    let buffer_hazard = |buffers| {
        hazard(
            &[Pass::Render],
            &AccessPlan {
                buffers,
                textures: Vec::new(),
            },
        )
    };
    let read = access(1, 0, BufferUse::StorageRead);
    let apart = access(2, 64, BufferUse::StorageReadWrite);
    let across = access(3, 32, BufferUse::StorageReadWrite);
    assert_eq!(buffer_hazard(vec![read, apart]), None);
    assert_eq!(
        buffer_hazard(vec![read, apart, across]),
        Some((0, in_pass_hazard(ObjectKind::Buffer, buffer.value(), 1, 3)))
    );
}

#[derive(Clone, Copy)]
enum Pass {
    Render,
    Compute,
}

fn texture_hazard(passes: &[Pass], accesses: &[TextureAccess]) -> Option<(usize, CommandValidationError)> {
    hazard(
        passes,
        &AccessPlan {
            buffers: Vec::new(),
            textures: accesses.to_vec(),
        },
    )
}

/// The pass and the pair of commands the plan is refused for.
fn hazard(passes: &[Pass], plan: &AccessPlan) -> Option<(usize, CommandValidationError)> {
    let operations = passes
        .iter()
        .map(|pass| match pass {
            Pass::Render => FrameOperation::Render(RenderPassPacket {
                descriptor: RenderPassDescriptor {
                    label: None,
                    color_attachments: Vec::new(),
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                },
                commands: Vec::new(),
            }),
            Pass::Compute => FrameOperation::Compute(ComputePassPacket {
                label: None,
                timestamp_writes: None,
                commands: Vec::new(),
            }),
        })
        .collect();
    let submission = OrderedSubmission {
        label: None,
        packets: vec![CommandPacket {
            label: None,
            operations,
        }],
    };
    match validate_render_pass_hazards(&submission, plan) {
        Ok(()) => None,
        Err(RhiError::InvalidCommand { operation, reason, .. }) => Some((operation, reason)),
        Err(other) => panic!("expected InvalidCommand, got {other:?}"),
    }
}

fn in_pass_hazard(
    kind: ObjectKind,
    handle_bits: u64,
    previous_command: usize,
    command: usize,
) -> CommandValidationError {
    CommandValidationError::InPassSynchronizationHazard {
        kind,
        handle_bits,
        previous_command,
        command,
    }
}

fn command_position(operation: usize, command: usize) -> CommandPosition {
    CommandPosition {
        operation,
        site: CommandSite::Command(command),
    }
}

fn texture(index: u32) -> TextureHandle {
    TextureHandle::from_parts(index, 1).unwrap()
}

fn sampled(operation: usize, command: usize, texture: TextureHandle) -> TextureAccess {
    TextureAccess {
        position: command_position(operation, command),
        texture,
        range: TextureSubresourceRange {
            base_mip_level: 0,
            mip_level_count: 1,
            base_array_layer: 0,
            array_layer_count: 1,
        },
        aspect: TextureAspect::All,
        usage: TextureUse::SampledRead,
    }
}

fn stored(operation: usize, command: usize, texture: TextureHandle) -> TextureAccess {
    TextureAccess {
        usage: TextureUse::StorageReadWrite,
        ..sampled(operation, command, texture)
    }
}
