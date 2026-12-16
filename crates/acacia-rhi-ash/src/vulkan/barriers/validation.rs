use acacia_rhi::{
    AccessPlan, BufferAccess, CommandPosition, CommandSite, CommandValidationError, FrameOperation, ObjectKind,
    OrderedSubmission, RhiError, RhiResult, TextureAccess, TextureAspect,
};

use super::{
    mapping::{buffer_mapping, texture_mapping},
    state::{ImageAspect, overlaps, range_bounds},
};

pub(crate) fn render_operation_flags(submission: &OrderedSubmission) -> Vec<bool> {
    submission
        .packets
        .iter()
        .flat_map(|packet| &packet.operations)
        .map(|operation| matches!(operation, FrameOperation::Render(_)))
        .collect()
}

pub(crate) fn validate_render_pass_hazards(submission: &OrderedSubmission, plan: &AccessPlan) -> RhiResult<()> {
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
                ObjectKind::Buffer,
                current.buffer.value(),
                previous_command,
            ));
        }
    }
    Ok(())
}

fn validate_texture_hazards(render_operations: &[bool], accesses: &[TextureAccess]) -> RhiResult<()> {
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
                ObjectKind::Texture,
                current.texture.value(),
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
        && overlaps(previous_mip_start, previous_mip_end, current_mip_start, current_mip_end)
        && overlaps(
            previous_layer_start,
            previous_layer_end,
            current_layer_start,
            current_layer_end,
        )
}

fn aspects_overlap(previous: TextureAspect, current: TextureAspect) -> bool {
    // Two planes of one image share its layout, so they collide as whole
    // images do.
    let whole_layout = |aspect: TextureAspect| {
        matches!(
            aspect,
            TextureAspect::All | TextureAspect::Plane0 | TextureAspect::Plane1
        )
    };
    whole_layout(previous) || whole_layout(current) || previous == current
}

fn texture_mappings_conflict(previous: &TextureAccess, current: &TextureAccess) -> bool {
    let previous = texture_mapping(previous.usage, ImageAspect::Color);
    let current = texture_mapping(current.usage, ImageAspect::Color);
    previous.layout != current.layout || previous.access.conflicts_with(current.access)
}

fn render_hazard(
    operation: usize,
    command: usize,
    kind: ObjectKind,
    handle_bits: u64,
    previous_command: usize,
) -> RhiError {
    RhiError::InvalidCommand {
        operation,
        command: Some(command),
        pass: None,
        reason: CommandValidationError::InPassSynchronizationHazard {
            kind,
            handle_bits,
            previous_command,
            command,
        },
    }
}

#[cfg(test)]
#[path = "../../tests/vulkan/barriers/validation/mod.rs"]
mod tests;
