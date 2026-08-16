use acacia_rhi::{
    AccessPlan, BufferAccess, CommandPosition, CommandSite, FrameOperation, OrderedSubmission,
    RhiError, RhiResult, TextureAccess, TextureAspect,
};

use super::{
    mapping::{buffer_mapping, texture_mapping},
    state::{overlaps, range_bounds, ImageAspect},
};

pub(crate) fn render_operation_flags(submission: &OrderedSubmission) -> Vec<bool> {
    submission
        .packets
        .iter()
        .flat_map(|packet| &packet.operations)
        .map(|operation| matches!(operation, FrameOperation::Render(_)))
        .collect()
}

pub(crate) fn validate_render_pass_hazards(
    submission: &OrderedSubmission,
    plan: &AccessPlan,
) -> RhiResult<()> {
    let render_operations = render_operation_flags(submission);
    validate_buffer_hazards(&render_operations, &plan.buffers)?;
    validate_texture_hazards(&render_operations, &plan.textures)
}

fn validate_buffer_hazards(render_operations: &[bool], accesses: &[BufferAccess]) -> RhiResult<()> {
    for (current_index, current) in accesses.iter().enumerate() {
        for previous in &accesses[..current_index] {
            let Some((previous_command, current_command)) =
                render_command_pair(render_operations, previous.position, current.position)
            else {
                continue;
            };
            if previous.buffer != current.buffer
                || !buffer_ranges_overlap(previous, current)
                || !buffer_mapping(previous.usage).conflicts_with(buffer_mapping(current.usage))
            {
                continue;
            }
            return Err(render_hazard(
                current.position.operation,
                current_command,
                "buffer",
                current.buffer.to_bits(),
                previous_command,
            ));
        }
    }
    Ok(())
}

fn validate_texture_hazards(
    render_operations: &[bool],
    accesses: &[TextureAccess],
) -> RhiResult<()> {
    for (current_index, current) in accesses.iter().enumerate() {
        for previous in &accesses[..current_index] {
            let Some((previous_command, current_command)) =
                render_command_pair(render_operations, previous.position, current.position)
            else {
                continue;
            };
            if previous.texture != current.texture
                || !texture_ranges_overlap(previous, current)
                || !texture_mappings_conflict(previous, current)
            {
                continue;
            }
            return Err(render_hazard(
                current.position.operation,
                current_command,
                "texture",
                current.texture.to_bits(),
                previous_command,
            ));
        }
    }
    Ok(())
}

fn render_command_pair(
    render_operations: &[bool],
    previous: CommandPosition,
    current: CommandPosition,
) -> Option<(usize, usize)> {
    if previous.operation != current.operation || !render_operations[current.operation] {
        return None;
    }
    match (previous.site, current.site) {
        (CommandSite::Command(previous), CommandSite::Command(current)) if previous < current => {
            Some((previous, current))
        }
        _ => None,
    }
}

fn buffer_ranges_overlap(previous: &BufferAccess, current: &BufferAccess) -> bool {
    let (previous_start, previous_end) = range_bounds(previous.range);
    let (current_start, current_end) = range_bounds(current.range);
    overlaps(previous_start, previous_end, current_start, current_end)
}

fn texture_ranges_overlap(previous: &TextureAccess, current: &TextureAccess) -> bool {
    let previous_mip_start = u64::from(previous.range.base_mip_level);
    let previous_mip_end = previous_mip_start + u64::from(previous.range.mip_level_count);
    let current_mip_start = u64::from(current.range.base_mip_level);
    let current_mip_end = current_mip_start + u64::from(current.range.mip_level_count);
    let previous_layer_start = u64::from(previous.range.base_array_layer);
    let previous_layer_end = previous_layer_start + u64::from(previous.range.array_layer_count);
    let current_layer_start = u64::from(current.range.base_array_layer);
    let current_layer_end = current_layer_start + u64::from(current.range.array_layer_count);
    aspects_overlap(previous.aspect, current.aspect)
        && overlaps(
            previous_mip_start,
            previous_mip_end,
            current_mip_start,
            current_mip_end,
        )
        && overlaps(
            previous_layer_start,
            previous_layer_end,
            current_layer_start,
            current_layer_end,
        )
}

fn aspects_overlap(previous: TextureAspect, current: TextureAspect) -> bool {
    previous == TextureAspect::All || current == TextureAspect::All || previous == current
}

fn texture_mappings_conflict(previous: &TextureAccess, current: &TextureAccess) -> bool {
    let previous = texture_mapping(previous.usage, ImageAspect::Color);
    let current = texture_mapping(current.usage, ImageAspect::Color);
    previous.layout != current.layout || previous.access.conflicts_with(current.access)
}

fn render_hazard(
    operation: usize,
    command: usize,
    resource_kind: &'static str,
    resource_bits: u64,
    previous_command: usize,
) -> RhiError {
    RhiError::InvalidCommand {
        operation,
        command: Some(command),
        reason: format!(
            "Vulkan cannot synchronize {resource_kind} handle {resource_bits:#018x} between render commands {previous_command} and {command} without splitting the pass"
        ),
    }
}

#[cfg(test)]
mod tests {
    use acacia_rhi::{
        AccessPlan, BindGroupHandle, BufferAccess, BufferHandle, BufferRange, BufferUse,
        CommandPacket, CommandPosition, CommandSite, FrameOperation, OrderedSubmission,
        RenderCommand, RenderPassDescriptor, RenderPassPacket, RenderPipelineHandle, RhiError,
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
                reason,
            } => {
                assert_eq!(operation, 0);
                assert_eq!(command, Some(7));
                assert_eq!(
                    reason,
                    "Vulkan cannot synchronize buffer handle 0x0000000100000009 between render commands 3 and 7 without splitting the pass"
                );
            }
            other => panic!("expected InvalidCommand, got {other:?}"),
        }
    }
}
