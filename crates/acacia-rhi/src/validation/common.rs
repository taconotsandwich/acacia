use crate::{
    BufferHandle, BufferSlice, BufferUsages, CommandValidationError, GraphicsCapabilities, GraphicsFeatures,
    IMMEDIATE_DATA_ALIGNMENT, ObjectKind, QueryType, RhiError, RhiResult, TextureUsages, TimestampWrites,
    UsageMismatchError,
};

use super::resolver::{ResolvedBuffer, ValidationResolver};

pub(super) fn invalid(operation: usize, command: Option<usize>, reason: CommandValidationError) -> RhiError {
    RhiError::InvalidCommand {
        operation,
        command,
        pass: None,
        reason,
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
            CommandValidationError::HandleNotLive { kind },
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
            CommandValidationError::UnalignedValue { name, value, alignment },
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
            CommandValidationError::MissingFeature { feature: name },
        ))
    }
}

pub(super) fn require_buffer_usage(
    actual: BufferUsages,
    required: BufferUsages,
    operation: &'static str,
) -> RhiResult<()> {
    if actual.contains(required) {
        Ok(())
    } else {
        Err(RhiError::UsageMismatch {
            reason: UsageMismatchError::MissingBufferUsage {
                operation,
                required,
                actual,
            },
        })
    }
}

pub(super) fn require_texture_usage(
    actual: TextureUsages,
    required: TextureUsages,
    operation: &'static str,
) -> RhiResult<()> {
    if actual.contains(required) {
        Ok(())
    } else {
        Err(RhiError::UsageMismatch {
            reason: UsageMismatchError::MissingTextureUsage {
                operation,
                required,
                actual,
            },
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
    if length == 0 || offset.checked_add(length).is_none_or(|end| end > resource_size) {
        Err(invalid(
            operation,
            command,
            CommandValidationError::BufferRangeOutOfBounds {
                name,
                offset,
                length,
                buffer_size: resource_size,
            },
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
    let buffer = resolver.resolve_buffer(slice.buffer)?;
    require_buffer_not_mapped(operation, command, &buffer)?;
    require_buffer_usage(buffer.descriptor.usage, usage, "buffer slice")?;
    let size = slice
        .size
        .unwrap_or(buffer.descriptor.size.saturating_sub(slice.offset));
    if size == 0
        || slice.offset > buffer.descriptor.size
        || slice
            .offset
            .checked_add(size)
            .is_none_or(|end| end > buffer.descriptor.size)
    {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::BufferSliceOutOfBounds {
                offset: slice.offset,
                size,
                buffer_size: buffer.descriptor.size,
            },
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
    if !offset.is_multiple_of(IMMEDIATE_DATA_ALIGNMENT) || !data.len().is_multiple_of(IMMEDIATE_DATA_ALIGNMENT as usize)
    {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::ImmediateDataUnaligned {
                offset,
                length: data.len(),
                alignment: IMMEDIATE_DATA_ALIGNMENT,
            },
        ));
    }
    let end = u64::from(offset)
        .checked_add(data.len() as u64)
        .filter(|end| *end <= u64::from(capabilities.limits.max_immediate_data_size));
    if end.is_none() {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::ImmediateDataExceedsDeviceLimit {
                offset,
                length: data.len(),
                max_size: capabilities.limits.max_immediate_data_size,
            },
        ));
    }
    let total = pipeline_size.ok_or_else(|| invalid(operation, command, CommandValidationError::NoActivePipeline))?;
    let length = u32::try_from(data.len()).map_err(|_| {
        invalid(
            operation,
            command,
            CommandValidationError::ImmediateDataExceedsDeviceLimit {
                offset,
                length: data.len(),
                max_size: capabilities.limits.max_immediate_data_size,
            },
        )
    })?;
    if length == 0 || offset.checked_add(length).is_none_or(|end| end > total) {
        Err(invalid(
            operation,
            command,
            CommandValidationError::ImmediateDataOutOfPipelineRange {
                offset,
                length,
                pipeline_size: total,
            },
        ))
    } else {
        Ok(())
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
    require_buffer_usage(buffer.descriptor.usage, BufferUsages::INDIRECT, "buffer operation")?;
    if size == 0 || offset.checked_add(size).is_none_or(|end| end > buffer.descriptor.size) {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::IndirectBufferRangeOutOfBounds {
                offset,
                size,
                buffer_size: buffer.descriptor.size,
            },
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
            CommandValidationError::BufferHasActiveReadback,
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
    require_feature(
        operation,
        None,
        features,
        GraphicsFeatures::TIMESTAMP_QUERY,
        "TIMESTAMP_QUERY",
    )?;
    require_live(operation, None, ObjectKind::QuerySet, writes.query_set)?;
    if writes.beginning_of_pass.is_none() && writes.end_of_pass.is_none() {
        return Err(invalid(operation, None, CommandValidationError::EmptyTimestampWrites));
    }
    let query = resolver.resolve_query_set(writes.query_set)?;
    if query.descriptor.ty != QueryType::Timestamp {
        return Err(invalid(
            operation,
            None,
            CommandValidationError::InvalidTimestampQuerySetType {
                actual: query.descriptor.ty,
            },
        ));
    }
    for index in [writes.beginning_of_pass, writes.end_of_pass].into_iter().flatten() {
        if index >= query.descriptor.count {
            return Err(invalid(
                operation,
                None,
                CommandValidationError::TimestampQueryOutOfBounds {
                    index,
                    count: query.descriptor.count,
                },
            ));
        }
    }
    if let Some(index) = writes.beginning_of_pass
        && writes.beginning_of_pass == writes.end_of_pass
    {
        return Err(invalid(
            operation,
            None,
            CommandValidationError::DuplicatePassTimestampQuery { index },
        ));
    }
    Ok(())
}
