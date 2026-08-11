use crate::{
    BufferHandle, BufferSlice, BufferUsages, GraphicsCapabilities, GraphicsFeatures, ObjectKind,
    QueryType, RhiError, RhiResult, TimestampWrites,
};

use super::resolver::{ResolvedBuffer, ValidationResolver};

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

/// Checks that a resource was created with every usage bit a command needs.
///
/// Generic over the two usage bitflags so buffers and textures share one rule
/// and one error shape.
pub(super) fn require_usage<T>(actual: T, required: T, operation: &'static str) -> RhiResult<()>
where
    T: Copy + std::ops::BitAnd<Output = T> + PartialEq,
{
    if actual & required == required {
        Ok(())
    } else {
        Err(RhiError::UsageMismatch {
            reason: format!("{operation} lacks its required usage"),
        })
    }
}

/// Checks a nonempty `offset..offset + length` window against a resolved size.
pub(super) fn require_span(
    operation: usize,
    command: Option<usize>,
    resource_size: u64,
    offset: u64,
    length: u64,
    name: &'static str,
) -> RhiResult<()> {
    if length == 0
        || offset
            .checked_add(length)
            .is_none_or(|end| end > resource_size)
    {
        Err(invalid(
            operation,
            command,
            format!("{name} range is empty or out of bounds"),
        ))
    } else {
        Ok(())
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

pub(super) fn validate_buffer_slice(
    operation: usize,
    command: Option<usize>,
    slice: BufferSlice,
    usage: BufferUsages,
    resolver: &dyn ValidationResolver,
) -> RhiResult<u64> {
    require_live(operation, command, ObjectKind::Buffer, slice.buffer)?;
    if let Some(size) = slice.size {
        require_range(operation, command, slice.offset, size)?;
    }
    let buffer = resolver.resolve_buffer(slice.buffer)?;
    require_buffer_not_mapped(operation, command, &buffer)?;
    require_usage(buffer.descriptor.usage, usage, "buffer slice")?;
    let size = slice
        .size
        .unwrap_or(buffer.descriptor.size.saturating_sub(slice.offset));
    if slice.offset > buffer.descriptor.size
        || slice
            .offset
            .checked_add(size)
            .is_none_or(|end| end > buffer.descriptor.size)
    {
        return Err(invalid(
            operation,
            command,
            "buffer slice range is empty, overflowing, or out of bounds",
        ));
    }
    Ok(size)
}

pub(super) fn validate_immediate_data(
    operation: usize,
    command: Option<usize>,
    offset: u32,
    data: &[u8],
    capabilities: &GraphicsCapabilities,
    pipeline_size: Option<u32>,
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
        let total = pipeline_size.ok_or_else(|| {
            invalid(
                operation,
                command,
                "draw, dispatch, or immediate data command has no active pipeline",
            )
        })?;
        let length = u32::try_from(data.len())
            .map_err(|_| invalid(operation, command, "immediate data is too large"))?;
        if length == 0 || offset.checked_add(length).is_none_or(|end| end > total) {
            Err(invalid(
                operation,
                command,
                "immediate data range is empty, unaligned, overflowing, or outside the pipeline layout",
            ))
        } else {
            Ok(())
        }
    } else {
        Err(invalid(
            operation,
            command,
            "immediate data range is unaligned or exceeds the device limit",
        ))
    }
}

pub(super) fn validate_indirect_offset(
    operation: usize,
    command: Option<usize>,
    buffer: BufferHandle,
    offset: u64,
) -> RhiResult<()> {
    require_live(operation, command, ObjectKind::Buffer, buffer)?;
    require_aligned(operation, command, offset, 4, "indirect offset")?;
    Ok(())
}

pub(super) fn validate_indirect_buffer_range(
    operation: usize,
    command: Option<usize>,
    buffer: BufferHandle,
    offset: u64,
    size: u64,
    resolver: &dyn ValidationResolver,
) -> RhiResult<()> {
    validate_indirect_offset(operation, command, buffer, offset)?;
    let buffer = resolver.resolve_buffer(buffer)?;
    require_buffer_not_mapped(operation, command, &buffer)?;
    require_usage(
        buffer.descriptor.usage,
        BufferUsages::INDIRECT,
        "buffer operation",
    )?;
    if size == 0
        || offset
            .checked_add(size)
            .is_none_or(|end| end > buffer.descriptor.size)
    {
        return Err(invalid(
            operation,
            command,
            "buffer operation range is empty, overflowing, or out of bounds",
        ));
    }
    Ok(())
}

pub(super) fn require_buffer_not_mapped(
    operation: usize,
    command: Option<usize>,
    buffer: &ResolvedBuffer,
) -> RhiResult<()> {
    if buffer.mapped {
        Err(invalid(
            operation,
            command,
            "submission references a buffer with an active readback",
        ))
    } else {
        Ok(())
    }
}

pub(super) fn validate_timestamps(
    operation: usize,
    writes: Option<TimestampWrites>,
    features: GraphicsFeatures,
    resolver: &dyn ValidationResolver,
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
    let query = resolver.resolve_query_set(writes.query_set)?;
    if query.descriptor.ty != QueryType::Timestamp {
        return Err(invalid(
            operation,
            None,
            "pass timestamps require a timestamp query set",
        ));
    }
    for index in [writes.beginning_of_pass, writes.end_of_pass]
        .into_iter()
        .flatten()
    {
        if index >= query.descriptor.count {
            return Err(invalid(
                operation,
                None,
                "timestamp query index is out of bounds",
            ));
        }
    }
    if writes.beginning_of_pass.is_some() && writes.beginning_of_pass == writes.end_of_pass {
        return Err(invalid(
            operation,
            None,
            "beginning and end pass timestamps must use different queries",
        ));
    }
    Ok(())
}
