mod texture;

pub use texture::texture_copy_regions_overlap;

/// Whether two ranges of one buffer, both `size` bytes long, share a byte.
///
/// A copy whose source and destination overlap is undefined on every backend,
/// so it is rejected rather than left to the driver.
#[must_use]
pub fn buffer_copy_ranges_overlap(source_offset: u64, destination_offset: u64, size: u64) -> bool {
    source_offset < destination_offset.saturating_add(size) && destination_offset < source_offset.saturating_add(size)
}

use crate::{
    BufferHandle, BufferUsages, COPY_BUFFER_ALIGNMENT, CommandValidationError, GraphicsCapabilities, GraphicsFeatures,
    QUERY_RESOLVE_BUFFER_ALIGNMENT, QueryType, RhiResult, TextureCopySide, TextureUsages, TransferCommand,
};

use super::{
    common::{
        invalid, require_aligned, require_buffer_not_mapped, require_buffer_usage, require_feature, require_span,
        require_texture_usage,
    },
    resolver::{ResolvedBuffer, ResolvedTexture, ValidationResolver},
};
use texture::{validate_texel_layout, validate_texture_range, validate_texture_to_texture};

pub(super) fn validate_transfer(
    operation: usize,
    commands: &[TransferCommand],
    capabilities: &GraphicsCapabilities,
    resolver: &dyn ValidationResolver,
) -> RhiResult<()> {
    for (command_index, command) in commands.iter().enumerate() {
        let position = Some(command_index);
        match command {
            TransferCommand::WriteBuffer { buffer, offset, data } => {
                let length = data.len() as u64;
                require_aligned(
                    operation,
                    position,
                    *offset,
                    COPY_BUFFER_ALIGNMENT,
                    "buffer write offset",
                )?;
                require_aligned(operation, position, length, COPY_BUFFER_ALIGNMENT, "buffer write size")?;
                let destination = resolve_buffer(
                    operation,
                    position,
                    resolver,
                    *buffer,
                    BufferUsages::COPY_DST,
                    "buffer write",
                )?;
                require_span(
                    operation,
                    position,
                    destination.descriptor.size,
                    *offset,
                    length,
                    "buffer write",
                )?;
            }
            TransferCommand::WriteTexture {
                destination,
                layout,
                size,
                data,
            } => {
                let texture = resolve_texture(
                    operation,
                    position,
                    resolver,
                    *destination,
                    *size,
                    TextureUsages::COPY_DST,
                    "texture write",
                )?;
                validate_texel_layout(
                    operation,
                    position,
                    &texture.descriptor,
                    *destination,
                    *layout,
                    *size,
                    data.len() as u64,
                    false,
                    TextureCopySide::Destination,
                )?;
            }
            TransferCommand::CopyBufferToBuffer {
                source,
                source_offset,
                destination,
                destination_offset,
                size,
            } => {
                require_aligned(
                    operation,
                    position,
                    *source_offset,
                    COPY_BUFFER_ALIGNMENT,
                    "copy source offset",
                )?;
                require_aligned(
                    operation,
                    position,
                    *destination_offset,
                    COPY_BUFFER_ALIGNMENT,
                    "copy destination offset",
                )?;
                require_aligned(operation, position, *size, COPY_BUFFER_ALIGNMENT, "buffer copy size")?;
                if source == destination && buffer_copy_ranges_overlap(*source_offset, *destination_offset, *size) {
                    return Err(invalid(
                        operation,
                        position,
                        CommandValidationError::OverlappingBufferCopy {
                            source_offset: *source_offset,
                            destination_offset: *destination_offset,
                            size: *size,
                        },
                    ));
                }
                let source_buffer = resolve_buffer(
                    operation,
                    position,
                    resolver,
                    *source,
                    BufferUsages::COPY_SRC,
                    "buffer copy source",
                )?;
                require_span(
                    operation,
                    position,
                    source_buffer.descriptor.size,
                    *source_offset,
                    *size,
                    "buffer copy source",
                )?;
                let destination_buffer = resolve_buffer(
                    operation,
                    position,
                    resolver,
                    *destination,
                    BufferUsages::COPY_DST,
                    "buffer copy destination",
                )?;
                require_span(
                    operation,
                    position,
                    destination_buffer.descriptor.size,
                    *destination_offset,
                    *size,
                    "buffer copy destination",
                )?;
            }
            TransferCommand::CopyBufferToTexture {
                source,
                destination,
                size,
            } => {
                let texture = resolve_texture(
                    operation,
                    position,
                    resolver,
                    *destination,
                    *size,
                    TextureUsages::COPY_DST,
                    "texture copy destination",
                )?;
                let buffer = resolve_buffer(
                    operation,
                    position,
                    resolver,
                    source.buffer,
                    BufferUsages::COPY_SRC,
                    "buffer-texture copy",
                )?;
                validate_texel_layout(
                    operation,
                    position,
                    &texture.descriptor,
                    *destination,
                    source.layout,
                    *size,
                    buffer.descriptor.size,
                    true,
                    TextureCopySide::Destination,
                )?;
            }
            TransferCommand::CopyTextureToBuffer {
                source,
                destination,
                size,
            } => {
                let texture = resolve_texture(
                    operation,
                    position,
                    resolver,
                    *source,
                    *size,
                    TextureUsages::COPY_SRC,
                    "texture copy source",
                )?;
                let buffer = resolve_buffer(
                    operation,
                    position,
                    resolver,
                    destination.buffer,
                    BufferUsages::COPY_DST,
                    "buffer-texture copy",
                )?;
                validate_texel_layout(
                    operation,
                    position,
                    &texture.descriptor,
                    *source,
                    destination.layout,
                    *size,
                    buffer.descriptor.size,
                    true,
                    TextureCopySide::Source,
                )?;
            }
            TransferCommand::CopyTextureToTexture {
                source,
                destination,
                size,
            } => {
                let source_texture = resolve_texture(
                    operation,
                    position,
                    resolver,
                    *source,
                    *size,
                    TextureUsages::COPY_SRC,
                    "texture copy source",
                )?;
                let destination_texture = resolve_texture(
                    operation,
                    position,
                    resolver,
                    *destination,
                    *size,
                    TextureUsages::COPY_DST,
                    "texture copy destination",
                )?;
                validate_texture_to_texture(
                    operation,
                    position,
                    &source_texture.descriptor,
                    *source,
                    &destination_texture.descriptor,
                    *destination,
                    *size,
                )?;
            }
            TransferCommand::ClearBuffer { buffer, offset, size } => {
                let target = resolve_buffer(
                    operation,
                    position,
                    resolver,
                    *buffer,
                    BufferUsages::COPY_DST,
                    "clear buffer",
                )?;
                let length = size.unwrap_or(target.descriptor.size.saturating_sub(*offset));
                require_aligned(operation, position, *offset, COPY_BUFFER_ALIGNMENT, "clear offset")?;
                require_aligned(operation, position, length, COPY_BUFFER_ALIGNMENT, "clear size")?;
                require_span(
                    operation,
                    position,
                    target.descriptor.size,
                    *offset,
                    length,
                    "clear buffer",
                )?;
            }
            TransferCommand::ResolveQuerySet {
                query_set,
                first_query,
                query_count,
                destination,
                destination_offset,
            } => {
                let query = resolver.resolve_query_set(*query_set)?;
                if *query_count == 0
                    || first_query
                        .checked_add(*query_count)
                        .is_none_or(|end| end > query.descriptor.count)
                {
                    return Err(invalid(
                        operation,
                        position,
                        CommandValidationError::QueryRangeOutOfBounds {
                            first_query: *first_query,
                            query_count: *query_count,
                            available: query.descriptor.count,
                        },
                    ));
                }
                require_aligned(
                    operation,
                    position,
                    *destination_offset,
                    QUERY_RESOLVE_BUFFER_ALIGNMENT,
                    "query resolve offset",
                )?;
                let target = resolve_buffer(
                    operation,
                    position,
                    resolver,
                    *destination,
                    BufferUsages::QUERY_RESOLVE,
                    "query resolve destination",
                )?;
                require_span(
                    operation,
                    position,
                    target.descriptor.size,
                    *destination_offset,
                    u64::from(*query_count) * 8,
                    "query resolve destination",
                )?;
            }
            TransferCommand::WriteTimestamp { query_set, query_index } => {
                require_feature(
                    operation,
                    position,
                    capabilities.features,
                    GraphicsFeatures::TIMESTAMP_QUERY,
                    "TIMESTAMP_QUERY",
                )?;
                require_feature(
                    operation,
                    position,
                    capabilities.features,
                    GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS,
                    "TIMESTAMP_QUERY_INSIDE_ENCODERS",
                )?;
                let query = resolver.resolve_query_set(*query_set)?;
                if query.descriptor.ty != QueryType::Timestamp {
                    return Err(invalid(
                        operation,
                        position,
                        CommandValidationError::InvalidTimestampQuerySetType {
                            actual: query.descriptor.ty,
                        },
                    ));
                }
                if *query_index >= query.descriptor.count {
                    return Err(invalid(
                        operation,
                        position,
                        CommandValidationError::TimestampQueryOutOfBounds {
                            index: *query_index,
                            count: query.descriptor.count,
                        },
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Resolves a buffer, rejects one the host still holds, and checks the usage
/// the command needs.
///
/// A buffer with a readback in flight is unusable on either side of a transfer:
/// the range belongs to the host until the read completes.
fn resolve_buffer(
    operation: usize,
    command: Option<usize>,
    resolver: &dyn ValidationResolver,
    handle: BufferHandle,
    usage: BufferUsages,
    name: &'static str,
) -> RhiResult<ResolvedBuffer> {
    let buffer = resolver.resolve_buffer(handle)?;
    require_buffer_not_mapped(operation, command, &buffer)?;
    require_buffer_usage(buffer.descriptor.usage, usage, name)?;
    Ok(buffer)
}

fn resolve_texture(
    operation: usize,
    command: Option<usize>,
    resolver: &dyn ValidationResolver,
    view: crate::TextureCopyView,
    size: crate::Extent3d,
    usage: TextureUsages,
    name: &'static str,
) -> RhiResult<ResolvedTexture> {
    let texture = resolver.resolve_texture(view.texture)?;
    require_texture_usage(texture.descriptor.usage, usage, name)?;
    validate_texture_range(operation, command, &texture.descriptor, view, size)?;
    Ok(texture)
}
