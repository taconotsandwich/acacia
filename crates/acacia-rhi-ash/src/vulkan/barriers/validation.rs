use std::{
    collections::{HashMap, HashSet},
    hash::Hash,
};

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
    let contested = contested_accesses(
        render_operations,
        accesses,
        |access| (access.position, access.buffer),
        |first, access| buffer_mapping(first.usage).conflicts_with(buffer_mapping(access.usage)),
    );
    for (current_index, current) in contested.iter().enumerate() {
        for previous in &contested[..current_index] {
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
    let contested = contested_accesses(
        render_operations,
        accesses,
        |access| (access.position, access.texture),
        texture_mappings_conflict,
    );
    for (current_index, current) in contested.iter().enumerate() {
        for previous in &contested[..current_index] {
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

/// The accesses that can be half of a hazard, in their order: those that the
/// commands of a render pass make to a resource which one of them writes or
/// which they use in different layouts.
///
/// Nearly every draw of a pass reads the same few resources again, so a frame
/// has thousands of accesses and hardly ever one of these. Only these are worth
/// comparing pair by pair.
///
/// Comparing with the first access to a resource finds every such resource, as
/// every access here reads or writes: if none conflicts with the first, all of
/// them read it in one layout. An access that did neither would hide those
/// after it when it came first.
fn contested_accesses<'a, A, R: Copy + Eq + Hash>(
    render_operations: &[bool],
    accesses: &'a [A],
    place: impl Fn(&A) -> (CommandPosition, R),
    conflict: impl Fn(&A, &A) -> bool,
) -> Vec<&'a A> {
    let used_by_command = |access: &A| {
        let (position, resource) = place(access);
        (render_operations[position.operation] && matches!(position.site, CommandSite::Command(_)))
            .then_some((position.operation, resource))
    };
    let mut first_uses = HashMap::new();
    let mut contested = HashSet::new();
    for access in accesses {
        if let Some(used) = used_by_command(access) {
            let first = *first_uses.entry(used).or_insert(access);
            if conflict(first, access) {
                contested.insert(used);
            }
        }
    }
    accesses
        .iter()
        .filter(|access| used_by_command(access).is_some_and(|used| contested.contains(&used)))
        .collect()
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
