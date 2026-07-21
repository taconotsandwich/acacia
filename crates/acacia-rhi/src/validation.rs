use crate::{
    CommandPacket, ComputeCommand, FrameOperation, GraphicsCapabilities, GraphicsFeatures,
    ObjectKind, OrderedSubmission, RenderCommand, RhiError, RhiResult, TimestampWrites,
};

mod transfer;

impl CommandPacket {
    pub fn validate(&self, capabilities: &GraphicsCapabilities) -> RhiResult<()> {
        self.validate_from(capabilities, 0)
    }

    fn validate_from(
        &self,
        capabilities: &GraphicsCapabilities,
        operation_base: usize,
    ) -> RhiResult<()> {
        for (operation_index, operation) in self.operations.iter().enumerate() {
            let operation_index = operation_base + operation_index;
            match operation {
                FrameOperation::Render(packet) => {
                    validate_render(operation_index, packet, capabilities)?;
                }
                FrameOperation::Compute(packet) => {
                    validate_timestamps(
                        operation_index,
                        packet.timestamp_writes,
                        capabilities.features,
                    )?;
                    validate_compute(operation_index, &packet.commands, capabilities)?;
                }
                FrameOperation::Transfer(packet) => {
                    transfer::validate_transfer(
                        operation_index,
                        &packet.commands,
                        capabilities.features,
                    )?;
                }
            }
        }
        Ok(())
    }
}

impl OrderedSubmission {
    pub fn validate(&self, capabilities: &GraphicsCapabilities) -> RhiResult<()> {
        let mut operation_base = 0;
        for packet in &self.packets {
            packet.validate_from(capabilities, operation_base)?;
            operation_base += packet.operations.len();
        }
        Ok(())
    }
}

pub(super) fn invalid(
    operation: usize,
    command: Option<usize>,
    reason: impl Into<String>,
) -> RhiError {
    RhiError::InvalidCommand {
        operation,
        command,
        reason: reason.into(),
    }
}

pub(super) fn require_live<T>(
    operation: usize,
    command: Option<usize>,
    kind: ObjectKind,
    handle: crate::Handle<T>,
) -> RhiResult<()> {
    if handle.is_live() {
        Ok(())
    } else {
        Err(invalid(
            operation,
            command,
            format!("{kind:?} handle is not live"),
        ))
    }
}

fn validate_timestamps(
    operation: usize,
    writes: Option<TimestampWrites>,
    features: GraphicsFeatures,
) -> RhiResult<()> {
    let Some(writes) = writes else {
        return Ok(());
    };
    if !features.contains(GraphicsFeatures::TIMESTAMP_QUERY) {
        return Err(invalid(
            operation,
            None,
            "timestamp writes require TIMESTAMP_QUERY",
        ));
    }
    require_live(operation, None, ObjectKind::QuerySet, writes.query_set)?;
    if writes.beginning_of_pass.is_none() && writes.end_of_pass.is_none() {
        return Err(invalid(
            operation,
            None,
            "timestamp writes contain no query index",
        ));
    }
    Ok(())
}

fn validate_render(
    operation: usize,
    packet: &crate::RenderPassPacket,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if packet.descriptor.color_attachments.len()
        > capabilities.limits.max_color_attachments as usize
    {
        return Err(invalid(
            operation,
            None,
            "color attachment count exceeds the device limit",
        ));
    }
    validate_timestamps(
        operation,
        packet.descriptor.timestamp_writes,
        capabilities.features,
    )?;
    if let Some(mask) = packet.descriptor.multiview_mask {
        require_feature(
            operation,
            None,
            capabilities.features,
            GraphicsFeatures::MULTIVIEW,
            "MULTIVIEW",
        )?;
        if mask == 0 || mask.count_ones() > capabilities.limits.max_multiview_view_count {
            return Err(invalid(operation, None, "multiview mask is invalid"));
        }
    }
    for attachment in packet.descriptor.color_attachments.iter().flatten() {
        require_live(operation, None, ObjectKind::TextureView, attachment.view)?;
        if let Some(resolve) = attachment.resolve_target {
            require_live(operation, None, ObjectKind::TextureView, resolve)?;
        }
    }
    if let Some(attachment) = packet.descriptor.depth_stencil_attachment {
        require_live(operation, None, ObjectKind::TextureView, attachment.view)?;
    }
    if let Some(query_set) = packet.descriptor.occlusion_query_set {
        require_live(operation, None, ObjectKind::QuerySet, query_set)?;
    }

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

fn validate_compute(
    operation: usize,
    commands: &[ComputeCommand],
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    let mut has_pipeline = false;
    for (command_index, command) in commands.iter().enumerate() {
        let command_position = Some(command_index);
        match command {
            ComputeCommand::SetPipeline(handle) => {
                require_live(
                    operation,
                    command_position,
                    ObjectKind::ComputePipeline,
                    *handle,
                )?;
                has_pipeline = true;
            }
            ComputeCommand::SetBindGroup {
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
            ComputeCommand::SetImmediateData { offset, data } => {
                validate_immediate_data(operation, command_position, *offset, data, capabilities)?;
            }
            ComputeCommand::DispatchWorkgroups(size) => {
                require_pipeline(operation, command_position, has_pipeline)?;
                if size.contains(&0)
                    || size.iter().any(|value| {
                        *value > capabilities.limits.max_compute_workgroups_per_dimension
                    })
                {
                    return Err(invalid(
                        operation,
                        command_position,
                        "dispatch dimensions are invalid",
                    ));
                }
            }
            ComputeCommand::DispatchWorkgroupsIndirect { buffer, offset } => {
                require_pipeline(operation, command_position, has_pipeline)?;
                require_live(operation, command_position, ObjectKind::Buffer, *buffer)?;
                require_aligned(operation, command_position, *offset, 4, "indirect offset")?;
            }
        }
    }
    Ok(())
}

fn validate_slice(
    operation: usize,
    command: Option<usize>,
    slice: crate::BufferSlice,
) -> RhiResult<()> {
    require_live(operation, command, ObjectKind::Buffer, slice.buffer)?;
    if let Some(size) = slice.size {
        require_range(operation, command, slice.offset, size)?;
    }
    Ok(())
}

pub(super) fn validate_layout(
    operation: usize,
    command: Option<usize>,
    layout: crate::BufferDataLayout,
) -> RhiResult<()> {
    if layout.bytes_per_row == Some(0) || layout.rows_per_image == Some(0) {
        return Err(invalid(
            operation,
            command,
            "texture data layout contains zero",
        ));
    }
    Ok(())
}

pub(super) fn validate_extent(
    operation: usize,
    command: Option<usize>,
    size: crate::Extent3d,
) -> RhiResult<()> {
    if size.width == 0 || size.height == 0 || size.depth_or_array_layers == 0 {
        return Err(invalid(operation, command, "copy extent contains zero"));
    }
    Ok(())
}

pub(super) fn require_range(
    operation: usize,
    command: Option<usize>,
    offset: u64,
    size: u64,
) -> RhiResult<()> {
    if size == 0 || offset.checked_add(size).is_none() {
        Err(invalid(
            operation,
            command,
            "buffer range is empty or overflows",
        ))
    } else {
        Ok(())
    }
}

pub(super) fn require_aligned(
    operation: usize,
    command: Option<usize>,
    value: u64,
    alignment: u64,
    name: &'static str,
) -> RhiResult<()> {
    if value.is_multiple_of(alignment) {
        Ok(())
    } else {
        Err(invalid(
            operation,
            command,
            format!("{name} is not aligned to {alignment}"),
        ))
    }
}

fn require_pipeline(operation: usize, command: Option<usize>, present: bool) -> RhiResult<()> {
    if present {
        Ok(())
    } else {
        Err(invalid(
            operation,
            command,
            "draw or dispatch has no pipeline",
        ))
    }
}

fn require_index_buffer(operation: usize, command: Option<usize>, present: bool) -> RhiResult<()> {
    if present {
        Ok(())
    } else {
        Err(invalid(
            operation,
            command,
            "indexed draw has no index buffer",
        ))
    }
}

pub(super) fn require_feature(
    operation: usize,
    command: Option<usize>,
    available: GraphicsFeatures,
    required: GraphicsFeatures,
    name: &'static str,
) -> RhiResult<()> {
    if available.contains(required) {
        Ok(())
    } else {
        Err(invalid(
            operation,
            command,
            format!("command requires {name}"),
        ))
    }
}

fn validate_immediate_data(
    operation: usize,
    command: Option<usize>,
    offset: u32,
    data: &[u8],
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    require_feature(
        operation,
        command,
        capabilities.features,
        GraphicsFeatures::IMMEDIATE_DATA,
        "IMMEDIATE_DATA",
    )?;
    let end = u64::from(offset)
        .checked_add(data.len() as u64)
        .filter(|end| *end <= u64::from(capabilities.limits.max_immediate_data_size));
    if offset.is_multiple_of(4) && data.len().is_multiple_of(4) && end.is_some() {
        Ok(())
    } else {
        Err(invalid(
            operation,
            command,
            "immediate data range is unaligned or exceeds the device limit",
        ))
    }
}

fn validate_indirect_buffer(
    operation: usize,
    command_position: Option<usize>,
    command: &RenderCommand,
) -> RhiResult<()> {
    let handles = match command {
        RenderCommand::DrawIndirect { buffer, offset }
        | RenderCommand::DrawIndexedIndirect { buffer, offset }
        | RenderCommand::MultiDrawIndirect { buffer, offset, .. }
        | RenderCommand::MultiDrawIndexedIndirect { buffer, offset, .. } => {
            vec![(*buffer, *offset)]
        }
        RenderCommand::MultiDrawIndirectCount {
            buffer,
            offset,
            count_buffer,
            count_buffer_offset,
            ..
        }
        | RenderCommand::MultiDrawIndexedIndirectCount {
            buffer,
            offset,
            count_buffer,
            count_buffer_offset,
            ..
        } => vec![(*buffer, *offset), (*count_buffer, *count_buffer_offset)],
        _ => Vec::new(),
    };
    for (buffer, offset) in handles {
        require_live(operation, command_position, ObjectKind::Buffer, buffer)?;
        require_aligned(operation, command_position, offset, 4, "indirect offset")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
