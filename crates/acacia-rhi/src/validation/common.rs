use crate::{
    GraphicsCapabilities, GraphicsFeatures, ObjectKind, RenderCommand, RhiError, RhiResult,
    TimestampWrites,
};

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

pub(super) fn invalid_descriptor(object: &'static str, reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object,
        reason: reason.into(),
    }
}

pub(super) fn limit(name: &'static str, required: u64, supported: u64) -> RhiError {
    RhiError::LimitExceeded {
        name,
        required,
        supported,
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

pub(super) fn require_pipeline(
    operation: usize,
    command: Option<usize>,
    present: bool,
) -> RhiResult<()> {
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

pub(super) fn validate_slice(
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

pub(super) fn validate_immediate_data(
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

pub(super) fn validate_indirect_buffer(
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

pub(super) fn validate_timestamps(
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
