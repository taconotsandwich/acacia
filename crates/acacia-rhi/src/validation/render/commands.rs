use crate::{
    GraphicsCapabilities, GraphicsFeatures, QueryType, RenderCommand, RenderPassPacket, RhiError,
    RhiResult,
};

use super::{
    attachments::validate_attachments,
    draw::{
        validate_blend_constant, validate_counted_draw, validate_draw_ranges,
        validate_index_buffer, validate_index_range, validate_indirect_draw, validate_multi_draw,
        validate_scissor, validate_vertex_buffer, validate_viewport,
    },
    state::RenderState,
};
use crate::validation::{
    ValidationResolver,
    common::{invalid, require_feature, validate_indirect_offset},
};

pub(in crate::validation) fn validate_render(
    operation: usize,
    packet: &RenderPassPacket,
    capabilities: &GraphicsCapabilities,
    resolver: &dyn ValidationResolver,
) -> RhiResult<()> {
    validate_render_pass(operation, packet, capabilities, resolver)
        .map_err(|error| name_failing_pass(error, packet.descriptor.label.as_deref()))
}

/// Name the render pass a command failure came from. A submission reports one
/// flat operation index across every packet it merged, which on its own does
/// not say which graph pass recorded the command that failed.
fn name_failing_pass(error: RhiError, label: Option<&str>) -> RhiError {
    let Some(label) = label else {
        return error;
    };
    match error {
        RhiError::InvalidCommand {
            operation,
            command,
            reason,
        } => RhiError::InvalidCommand {
            operation,
            command,
            reason: format!("render pass `{label}`: {reason}"),
        },
        other => other,
    }
}

fn validate_render_pass(
    operation: usize,
    packet: &RenderPassPacket,
    capabilities: &GraphicsCapabilities,
    resolver: &dyn ValidationResolver,
) -> RhiResult<()> {
    let attachments = validate_attachments(operation, packet, capabilities, resolver)?;
    let occlusion_query = packet
        .descriptor
        .occlusion_query_set
        .map(|handle| resolver.resolve_query_set(handle))
        .transpose()?;
    if occlusion_query
        .as_ref()
        .is_some_and(|query| query.descriptor.ty != QueryType::Occlusion)
    {
        return Err(invalid(
            operation,
            None,
            "render pass occlusion query set has the wrong type",
        ));
    }

    let mut state = RenderState::new(capabilities);
    let mut occlusion_query_active = false;
    for (command_index, command) in packet.commands.iter().enumerate() {
        let command_position = Some(command_index);
        match command {
            RenderCommand::SetPipeline(handle) => {
                state.set_pipeline(operation, command_position, *handle, &attachments, resolver)?
            }
            RenderCommand::SetBindGroup {
                index,
                bind_group,
                dynamic_offsets,
            } => state.set_bind_group(
                operation,
                command_position,
                *index,
                *bind_group,
                dynamic_offsets,
                resolver,
            )?,
            RenderCommand::SetVertexBuffer { slot, slice } => {
                validate_vertex_buffer(
                    operation,
                    command_position,
                    *slot,
                    *slice,
                    capabilities,
                    resolver,
                )?;
                state.set_vertex_buffer(*slot);
            }
            RenderCommand::SetIndexBuffer { slice, format } => {
                let size =
                    validate_index_buffer(operation, command_position, *slice, *format, resolver)?;
                state.set_index_buffer(*format, size);
            }
            RenderCommand::SetViewport {
                x,
                y,
                width,
                height,
                min_depth,
                max_depth,
            } => validate_viewport(
                operation,
                command_position,
                [*x, *y, *width, *height, *min_depth, *max_depth],
                capabilities.limits.max_texture_dimension_2d,
            )?,
            RenderCommand::SetScissorRect {
                x,
                y,
                width,
                height,
            } => validate_scissor(
                operation,
                command_position,
                [*x, *y, *width, *height],
                attachments.extent,
            )?,
            RenderCommand::SetBlendConstant(color) => {
                validate_blend_constant(operation, command_position, *color)?;
            }
            RenderCommand::SetImmediateData { offset, data } => state.validate_immediate_data(
                operation,
                command_position,
                *offset,
                data,
                capabilities,
            )?,
            RenderCommand::BeginOcclusionQuery(index) => {
                if occlusion_query.is_none() || occlusion_query_active {
                    return Err(invalid(
                        operation,
                        command_position,
                        "occlusion query begin is not valid here",
                    ));
                }
                if occlusion_query
                    .as_ref()
                    .is_some_and(|query| *index >= query.descriptor.count)
                {
                    return Err(invalid(
                        operation,
                        command_position,
                        "occlusion query index is out of bounds",
                    ));
                }
                occlusion_query_active = true;
            }
            RenderCommand::EndOcclusionQuery => {
                if !occlusion_query_active {
                    return Err(invalid(
                        operation,
                        command_position,
                        "no occlusion query is active",
                    ));
                }
                occlusion_query_active = false;
            }
            RenderCommand::Draw {
                vertices,
                instances,
            } => {
                state.validate_draw_prerequisites(operation, command_position, false)?;
                validate_draw_ranges(
                    operation,
                    command_position,
                    &[vertices.clone(), instances.clone()],
                )?;
                state.validate_draw(operation, command_position, false)?;
            }
            RenderCommand::DrawIndexed {
                indices, instances, ..
            } => {
                state.validate_draw_prerequisites(operation, command_position, true)?;
                validate_draw_ranges(
                    operation,
                    command_position,
                    &[indices.clone(), instances.clone()],
                )?;
                let (format, size) = state.index_binding();
                validate_index_range(operation, command_position, indices, format, size)?;
                state.validate_draw(operation, command_position, true)?;
            }
            RenderCommand::DrawIndirect { buffer, offset } => {
                state.validate_draw_prerequisites(operation, command_position, false)?;
                validate_indirect_offset(operation, command_position, *buffer, *offset)?;
                state.validate_draw(operation, command_position, false)?;
                validate_indirect_draw(
                    operation,
                    command_position,
                    *buffer,
                    *offset,
                    16,
                    resolver,
                )?;
            }
            RenderCommand::DrawIndexedIndirect { buffer, offset } => {
                state.validate_draw_prerequisites(operation, command_position, true)?;
                validate_indirect_offset(operation, command_position, *buffer, *offset)?;
                state.validate_draw(operation, command_position, true)?;
                validate_indirect_draw(
                    operation,
                    command_position,
                    *buffer,
                    *offset,
                    20,
                    resolver,
                )?;
            }
            RenderCommand::MultiDrawIndirect {
                buffer,
                offset,
                count,
            } => {
                require_multi_draw(operation, command_position, capabilities, false)?;
                state.validate_draw_prerequisites(operation, command_position, false)?;
                validate_indirect_offset(operation, command_position, *buffer, *offset)?;
                state.validate_draw(operation, command_position, false)?;
                validate_multi_draw(
                    operation,
                    command_position,
                    *buffer,
                    *offset,
                    *count,
                    16,
                    resolver,
                )?;
            }
            RenderCommand::MultiDrawIndexedIndirect {
                buffer,
                offset,
                count,
            } => {
                require_multi_draw(operation, command_position, capabilities, false)?;
                state.validate_draw_prerequisites(operation, command_position, true)?;
                validate_indirect_offset(operation, command_position, *buffer, *offset)?;
                if *count != 0 {
                    state.validate_draw(operation, command_position, true)?;
                }
                validate_multi_draw(
                    operation,
                    command_position,
                    *buffer,
                    *offset,
                    *count,
                    20,
                    resolver,
                )?;
            }
            RenderCommand::MultiDrawIndirectCount {
                buffer,
                offset,
                count_buffer,
                count_buffer_offset,
                max_count,
            } => {
                require_multi_draw(operation, command_position, capabilities, true)?;
                state.validate_draw_prerequisites(operation, command_position, false)?;
                validate_indirect_offset(operation, command_position, *buffer, *offset)?;
                validate_indirect_offset(
                    operation,
                    command_position,
                    *count_buffer,
                    *count_buffer_offset,
                )?;
                state.validate_draw(operation, command_position, false)?;
                validate_counted_draw(
                    operation,
                    command_position,
                    *buffer,
                    *offset,
                    *count_buffer,
                    *count_buffer_offset,
                    *max_count,
                    16,
                    resolver,
                )?;
            }
            RenderCommand::MultiDrawIndexedIndirectCount {
                buffer,
                offset,
                count_buffer,
                count_buffer_offset,
                max_count,
            } => {
                require_multi_draw(operation, command_position, capabilities, true)?;
                state.validate_draw_prerequisites(operation, command_position, true)?;
                validate_indirect_offset(operation, command_position, *buffer, *offset)?;
                validate_indirect_offset(
                    operation,
                    command_position,
                    *count_buffer,
                    *count_buffer_offset,
                )?;
                state.validate_draw(operation, command_position, true)?;
                validate_counted_draw(
                    operation,
                    command_position,
                    *buffer,
                    *offset,
                    *count_buffer,
                    *count_buffer_offset,
                    *max_count,
                    20,
                    resolver,
                )?;
            }
            RenderCommand::SetStencilReference(_) => {}
        }
    }
    if occlusion_query_active {
        return Err(invalid(operation, None, "occlusion query was not ended"));
    }
    Ok(())
}

fn require_multi_draw(
    operation: usize,
    command: Option<usize>,
    capabilities: &GraphicsCapabilities,
    counted: bool,
) -> RhiResult<()> {
    let (feature, name) = if counted {
        (
            GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT,
            "MULTI_DRAW_INDIRECT_COUNT",
        )
    } else {
        (GraphicsFeatures::MULTI_DRAW_INDIRECT, "MULTI_DRAW_INDIRECT")
    };
    require_feature(operation, command, capabilities.features, feature, name)
}
