use std::ops::Range;

use crate::{
    BufferHandle, BufferSlice, BufferUsages, Color, CommandValidationError, GraphicsCapabilities, IndexFormat,
    RhiResult, VERTEX_BUFFER_OFFSET_ALIGNMENT,
};

use crate::validation::{
    common::{
        invalid, require_aligned, validate_buffer_slice, validate_indirect_buffer_range, validate_indirect_offset,
    },
    resolver::ValidationResolver,
};

pub(super) fn validate_vertex_buffer(
    operation: usize,
    command: Option<usize>,
    slot: u32,
    slice: BufferSlice,
    capabilities: &GraphicsCapabilities,
    resolver: &dyn ValidationResolver,
) -> RhiResult<()> {
    if slot >= capabilities.limits.max_vertex_buffers {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::VertexBufferSlotOutOfBounds {
                slot,
                max_vertex_buffers: capabilities.limits.max_vertex_buffers,
            },
        ));
    }
    validate_buffer_slice(operation, command, slice, BufferUsages::VERTEX, resolver)?;
    require_aligned(
        operation,
        command,
        slice.offset,
        VERTEX_BUFFER_OFFSET_ALIGNMENT,
        "vertex buffer offset",
    )
}

pub(super) fn validate_index_buffer(
    operation: usize,
    command: Option<usize>,
    slice: BufferSlice,
    format: IndexFormat,
    resolver: &dyn ValidationResolver,
) -> RhiResult<u64> {
    let size = validate_buffer_slice(operation, command, slice, BufferUsages::INDEX, resolver)?;
    let alignment = index_size(format);
    if !slice.offset.is_multiple_of(alignment) || !size.is_multiple_of(alignment) {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::IndexBufferUnaligned {
                format,
                offset: slice.offset,
                size,
                alignment,
            },
        ));
    }
    Ok(size)
}

pub(super) fn validate_viewport(
    operation: usize,
    command: Option<usize>,
    values: [f32; 6],
    max_dimension: u32,
) -> RhiResult<()> {
    let [x, y, width, height, min_depth, max_depth] = values;
    let max_size = max_dimension as f32;
    let max_position = max_size * 2.0;
    if !values.into_iter().all(f32::is_finite)
        || width < 0.0
        || height < 0.0
        || !(0.0..=1.0).contains(&min_depth)
        || !(min_depth..=1.0).contains(&max_depth)
    {
        return Err(invalid(operation, command, CommandValidationError::InvalidViewport));
    }
    if width > max_size
        || height > max_size
        || x < -max_position
        || y < -max_position
        || x + width > max_position - 1.0
        || y + height > max_position - 1.0
    {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::ViewportOutOfBounds { max_dimension },
        ));
    }
    Ok(())
}

pub(super) fn validate_scissor(
    operation: usize,
    command: Option<usize>,
    rect: [u32; 4],
    extent: [u32; 2],
) -> RhiResult<()> {
    let [x, y, width, height] = rect;
    if x.checked_add(width).is_none_or(|end| end > extent[0]) || y.checked_add(height).is_none_or(|end| end > extent[1])
    {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::ScissorRectOutOfBounds {
                x,
                y,
                width,
                height,
                attachment_width: extent[0],
                attachment_height: extent[1],
            },
        ));
    }
    Ok(())
}

pub(super) fn validate_blend_constant(operation: usize, command: Option<usize>, color: Color) -> RhiResult<()> {
    if ![color.r, color.g, color.b, color.a].into_iter().all(f64::is_finite) {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::NonFiniteBlendConstant,
        ));
    }
    Ok(())
}

pub(super) fn validate_draw_ranges(operation: usize, command: Option<usize>, ranges: &[Range<u32>]) -> RhiResult<()> {
    if let Some(range) = ranges.iter().find(|range| range.start > range.end) {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::ReversedDrawRange {
                start: range.start,
                end: range.end,
            },
        ));
    }
    Ok(())
}

pub(super) fn validate_index_range(
    operation: usize,
    command: Option<usize>,
    indices: &Range<u32>,
    format: IndexFormat,
    bound_size: u64,
) -> RhiResult<()> {
    let size = index_size(format);
    let offset = u64::from(indices.start).checked_mul(size).ok_or_else(|| {
        invalid(
            operation,
            command,
            CommandValidationError::IndexOffsetOverflow {
                start: indices.start,
                format,
            },
        )
    })?;
    let index_count = indices.end.saturating_sub(indices.start);
    let count = u64::from(index_count).checked_mul(size).ok_or_else(|| {
        invalid(
            operation,
            command,
            CommandValidationError::IndexCountOverflow {
                count: index_count,
                format,
            },
        )
    })?;
    if offset.checked_add(count).is_none_or(|end| end > bound_size) {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::IndexRangeOutOfBounds {
                start: indices.start,
                end: indices.end,
                format,
                bound_size,
            },
        ));
    }
    Ok(())
}

pub(super) fn validate_indirect_draw(
    operation: usize,
    command: Option<usize>,
    buffer: BufferHandle,
    offset: u64,
    size: u64,
    resolver: &dyn ValidationResolver,
) -> RhiResult<()> {
    validate_indirect_buffer_range(operation, command, buffer, offset, size, resolver)
}

pub(super) fn validate_multi_draw(
    operation: usize,
    command: Option<usize>,
    buffer: BufferHandle,
    offset: u64,
    count: u32,
    stride: u64,
    resolver: &dyn ValidationResolver,
) -> RhiResult<()> {
    validate_indirect_buffer_range(
        operation,
        command,
        buffer,
        offset,
        indirect_bytes(operation, command, count, stride)?,
        resolver,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn validate_counted_draw(
    operation: usize,
    command: Option<usize>,
    buffer: BufferHandle,
    offset: u64,
    count_buffer: BufferHandle,
    count_buffer_offset: u64,
    max_count: u32,
    stride: u64,
    resolver: &dyn ValidationResolver,
) -> RhiResult<()> {
    validate_indirect_offset(operation, command, buffer, offset)?;
    validate_indirect_offset(operation, command, count_buffer, count_buffer_offset)?;
    let bytes = indirect_bytes(operation, command, max_count, stride)?;
    validate_indirect_buffer_range(operation, command, buffer, offset, bytes, resolver)?;
    validate_indirect_buffer_range(operation, command, count_buffer, count_buffer_offset, 4, resolver)
}

fn indirect_bytes(operation: usize, command: Option<usize>, count: u32, stride: u64) -> RhiResult<u64> {
    if count == 0 {
        return Err(invalid(operation, command, CommandValidationError::ZeroMultiDrawCount));
    }
    u64::from(count).checked_mul(stride).ok_or_else(|| {
        invalid(
            operation,
            command,
            CommandValidationError::MultiDrawIndirectRangeOverflow { count, stride },
        )
    })
}

const fn index_size(format: IndexFormat) -> u64 {
    match format {
        IndexFormat::Uint16 => 2,
        IndexFormat::Uint32 => 4,
    }
}
