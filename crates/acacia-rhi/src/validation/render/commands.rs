use crate::{GraphicsCapabilities, GraphicsFeatures, ObjectKind, RenderCommand, RhiResult};

use super::{attachments::validate_attachments, state::require_index_buffer};
use crate::validation::common::{
    invalid, require_feature, require_live, require_pipeline, validate_immediate_data,
    validate_indirect_buffer, validate_slice,
};

pub(in crate::validation) fn validate_render(
    operation: usize,
    packet: &crate::RenderPassPacket,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    validate_attachments(operation, packet, capabilities)?;

    let mut has_pipeline = false;
    let mut has_index_buffer = false;
    let mut occlusion_query_active = false;
    for (command_index, command) in packet.commands.iter().enumerate() {
        let command_position = Some(command_index);
        match command {
            RenderCommand::SetPipeline(handle) => {
                require_live(
                    operation,
                    command_position,
                    ObjectKind::RenderPipeline,
                    *handle,
                )?;
                has_pipeline = true;
            }
            RenderCommand::SetBindGroup {
                index, bind_group, ..
            } => {
                if *index >= capabilities.limits.max_bind_groups {
                    return Err(invalid(
                        operation,
                        command_position,
                        "bind group index exceeds the device limit",
                    ));
                }
                require_live(
                    operation,
                    command_position,
                    ObjectKind::BindGroup,
                    *bind_group,
                )?;
            }
            RenderCommand::SetVertexBuffer { slot, slice } => {
                if *slot >= capabilities.limits.max_vertex_buffers {
                    return Err(invalid(
                        operation,
                        command_position,
                        "vertex buffer slot exceeds the device limit",
                    ));
                }
                validate_slice(operation, command_position, *slice)?;
            }
            RenderCommand::SetIndexBuffer { slice, .. } => {
                validate_slice(operation, command_position, *slice)?;
                has_index_buffer = true;
            }
            RenderCommand::SetViewport {
                x,
                y,
                width,
                height,
                min_depth,
                max_depth,
            } => {
                if ![*x, *y, *width, *height, *min_depth, *max_depth]
                    .into_iter()
                    .all(f32::is_finite)
                    || *width < 0.0
                    || *height < 0.0
                    || !(0.0..=1.0).contains(min_depth)
                    || !(0.0..=1.0).contains(max_depth)
                    || min_depth > max_depth
                {
                    return Err(invalid(operation, command_position, "viewport is invalid"));
                }
            }
            RenderCommand::SetImmediateData { offset, data } => {
                validate_immediate_data(operation, command_position, *offset, data, capabilities)?;
            }
            RenderCommand::BeginOcclusionQuery(_) => {
                if packet.descriptor.occlusion_query_set.is_none() || occlusion_query_active {
                    return Err(invalid(
                        operation,
                        command_position,
                        "occlusion query begin is not valid here",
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
            RenderCommand::Draw { .. } | RenderCommand::DrawIndirect { .. } => {
                require_pipeline(operation, command_position, has_pipeline)?;
                validate_indirect_buffer(operation, command_position, command)?;
            }
            RenderCommand::DrawIndexed { .. } | RenderCommand::DrawIndexedIndirect { .. } => {
                require_pipeline(operation, command_position, has_pipeline)?;
                require_index_buffer(operation, command_position, has_index_buffer)?;
                validate_indirect_buffer(operation, command_position, command)?;
            }
            RenderCommand::MultiDrawIndirect { .. }
            | RenderCommand::MultiDrawIndexedIndirect { .. } => {
                require_feature(
                    operation,
                    command_position,
                    capabilities.features,
                    GraphicsFeatures::MULTI_DRAW_INDIRECT,
                    "MULTI_DRAW_INDIRECT",
                )?;
                require_pipeline(operation, command_position, has_pipeline)?;
                if matches!(command, RenderCommand::MultiDrawIndexedIndirect { .. }) {
                    require_index_buffer(operation, command_position, has_index_buffer)?;
                }
                validate_indirect_buffer(operation, command_position, command)?;
            }
            RenderCommand::MultiDrawIndirectCount { .. }
            | RenderCommand::MultiDrawIndexedIndirectCount { .. } => {
                require_feature(
                    operation,
                    command_position,
                    capabilities.features,
                    GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT,
                    "MULTI_DRAW_INDIRECT_COUNT",
                )?;
                require_pipeline(operation, command_position, has_pipeline)?;
                if matches!(command, RenderCommand::MultiDrawIndexedIndirectCount { .. }) {
                    require_index_buffer(operation, command_position, has_index_buffer)?;
                }
                validate_indirect_buffer(operation, command_position, command)?;
            }
            RenderCommand::SetScissorRect { .. }
            | RenderCommand::SetBlendConstant(_)
            | RenderCommand::SetStencilReference(_) => {}
        }
    }
    if occlusion_query_active {
        return Err(invalid(operation, None, "occlusion query was not ended"));
    }
    Ok(())
}
