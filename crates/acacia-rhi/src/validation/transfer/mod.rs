mod texture;

pub use texture::texture_copy_regions_overlap;

/// Whether two ranges of one buffer, both `size` bytes long, share a byte.
///
/// A copy whose source and destination overlap is undefined on every backend,
/// so it is rejected rather than left to the driver.
#[must_use]
pub fn buffer_copy_ranges_overlap(source_offset: u64, destination_offset: u64, size: u64) -> bool {
    source_offset < destination_offset.saturating_add(size)
        && destination_offset < source_offset.saturating_add(size)
}

use crate::{GraphicsFeatures, ObjectKind, RhiResult, TransferCommand};

use super::common::{invalid, require_aligned, require_feature, require_live, require_range};
use texture::{
    validate_copy_buffer_to_texture, validate_copy_texture_to_buffer,
    validate_copy_texture_to_texture, validate_write_texture,
};

pub(super) fn validate_transfer(
    operation: usize,
    commands: &[TransferCommand],
    features: GraphicsFeatures,
) -> RhiResult<()> {
    for (command_index, command) in commands.iter().enumerate() {
        let position = Some(command_index);
        match command {
            TransferCommand::WriteBuffer {
                buffer,
                offset,
                data,
            } => {
                require_live(operation, position, ObjectKind::Buffer, *buffer)?;
                require_range(operation, position, *offset, data.len() as u64)?;
                require_aligned(operation, position, *offset, 4, "buffer write offset")?;
                require_aligned(
                    operation,
                    position,
                    data.len() as u64,
                    4,
                    "buffer write size",
                )?;
            }
            TransferCommand::WriteTexture {
                destination,
                layout,
                size,
                data,
            } => validate_write_texture(operation, position, destination, *layout, *size, data)?,
            TransferCommand::CopyBufferToBuffer {
                source,
                source_offset,
                destination,
                destination_offset,
                size,
            } => {
                require_live(operation, position, ObjectKind::Buffer, *source)?;
                require_live(operation, position, ObjectKind::Buffer, *destination)?;
                require_range(operation, position, *source_offset, *size)?;
                require_range(operation, position, *destination_offset, *size)?;
                require_aligned(operation, position, *source_offset, 4, "copy source offset")?;
                require_aligned(
                    operation,
                    position,
                    *destination_offset,
                    4,
                    "copy destination offset",
                )?;
                require_aligned(operation, position, *size, 4, "buffer copy size")?;
            }
            TransferCommand::CopyBufferToTexture {
                source,
                destination,
                size,
            } => validate_copy_buffer_to_texture(operation, position, source, destination, *size)?,
            TransferCommand::CopyTextureToBuffer {
                source,
                destination,
                size,
            } => validate_copy_texture_to_buffer(operation, position, source, destination, *size)?,
            TransferCommand::CopyTextureToTexture {
                source,
                destination,
                size,
            } => validate_copy_texture_to_texture(operation, position, source, destination, *size)?,
            TransferCommand::ClearBuffer {
                buffer,
                offset,
                size,
            } => {
                require_live(operation, position, ObjectKind::Buffer, *buffer)?;
                require_aligned(operation, position, *offset, 4, "clear offset")?;
                if let Some(size) = size {
                    require_aligned(operation, position, *size, 4, "clear size")?;
                    require_range(operation, position, *offset, *size)?;
                }
            }
            TransferCommand::ResolveQuerySet {
                query_set,
                first_query,
                query_count,
                destination,
                destination_offset,
            } => {
                require_live(operation, position, ObjectKind::QuerySet, *query_set)?;
                require_live(operation, position, ObjectKind::Buffer, *destination)?;
                if *query_count == 0 || first_query.checked_add(*query_count).is_none() {
                    return Err(invalid(operation, position, "query range is invalid"));
                }
                require_aligned(
                    operation,
                    position,
                    *destination_offset,
                    8,
                    "query destination offset",
                )?;
            }
            TransferCommand::WriteTimestamp { query_set, .. } => {
                require_feature(
                    operation,
                    position,
                    features,
                    GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS,
                    "TIMESTAMP_QUERY_INSIDE_ENCODERS",
                )?;
                require_live(operation, position, ObjectKind::QuerySet, *query_set)?;
            }
        }
    }
    Ok(())
}
