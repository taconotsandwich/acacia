use crate::{
    BufferDataLayout, Extent3d, RhiResult, TextureAspect, TextureCopyView, TextureDescriptor,
    TextureDimension, TransferCommand, TransferPacket,
    validation::{ResolvedTexture, TextureSubresourceRange},
};

use super::{
    AccessPlan, BufferRange, BufferUse, CommandPosition, CommandSite, SubmissionCatalog,
    TextureAccess, TextureUse,
};

/// A resolved query result is one `u64` per query.
const QUERY_RESULT_SIZE: u64 = 8;

pub(super) fn collect_transfer_accesses(
    operation: usize,
    packet: &TransferPacket,
    catalog: &dyn SubmissionCatalog,
    plan: &mut AccessPlan,
) -> RhiResult<()> {
    for (command_index, command) in packet.commands.iter().enumerate() {
        let position = CommandPosition {
            operation,
            site: CommandSite::Command(command_index),
        };
        match command {
            TransferCommand::WriteBuffer {
                buffer,
                offset,
                data,
            } => plan.push_buffer(
                position,
                *buffer,
                BufferRange {
                    offset: *offset,
                    size: Some(data.len() as u64),
                },
                BufferUse::TransferDestination,
                catalog,
            )?,
            TransferCommand::WriteTexture {
                destination,
                layout: _layout,
                size,
                data: _data,
            } => {
                let (_texture, access) = texture_copy_access(
                    position,
                    *destination,
                    *size,
                    TextureUse::TransferDestination,
                    catalog,
                )?;
                plan.textures.push(access);
            }
            TransferCommand::CopyBufferToBuffer {
                source,
                source_offset,
                destination,
                destination_offset,
                size,
            } => {
                plan.push_buffer(
                    position,
                    *source,
                    BufferRange {
                        offset: *source_offset,
                        size: Some(*size),
                    },
                    BufferUse::TransferSource,
                    catalog,
                )?;
                plan.push_buffer(
                    position,
                    *destination,
                    BufferRange {
                        offset: *destination_offset,
                        size: Some(*size),
                    },
                    BufferUse::TransferDestination,
                    catalog,
                )?;
            }
            TransferCommand::CopyBufferToTexture {
                source,
                destination,
                size,
            } => {
                let (texture, access) = texture_copy_access(
                    position,
                    *destination,
                    *size,
                    TextureUse::TransferDestination,
                    catalog,
                )?;
                plan.push_buffer(
                    position,
                    source.buffer,
                    buffer_texture_range(
                        source.layout,
                        *size,
                        &texture.descriptor,
                        destination.aspect,
                    ),
                    BufferUse::TransferSource,
                    catalog,
                )?;
                plan.textures.push(access);
            }
            TransferCommand::CopyTextureToBuffer {
                source,
                destination,
                size,
            } => {
                let (texture, access) = texture_copy_access(
                    position,
                    *source,
                    *size,
                    TextureUse::TransferSource,
                    catalog,
                )?;
                plan.textures.push(access);
                plan.push_buffer(
                    position,
                    destination.buffer,
                    buffer_texture_range(
                        destination.layout,
                        *size,
                        &texture.descriptor,
                        source.aspect,
                    ),
                    BufferUse::TransferDestination,
                    catalog,
                )?;
            }
            TransferCommand::CopyTextureToTexture {
                source,
                destination,
                size,
            } => {
                let (_source_texture, source_access) = texture_copy_access(
                    position,
                    *source,
                    *size,
                    TextureUse::TransferSource,
                    catalog,
                )?;
                let (_destination_texture, destination_access) = texture_copy_access(
                    position,
                    *destination,
                    *size,
                    TextureUse::TransferDestination,
                    catalog,
                )?;
                plan.textures.push(source_access);
                plan.textures.push(destination_access);
            }
            TransferCommand::ClearBuffer {
                buffer,
                offset,
                size,
            } => plan.push_buffer(
                position,
                *buffer,
                BufferRange {
                    offset: *offset,
                    size: *size,
                },
                BufferUse::TransferDestination,
                catalog,
            )?,
            TransferCommand::ResolveQuerySet {
                query_set: _query_set,
                first_query: _first_query,
                query_count,
                destination,
                destination_offset,
            } => {
                // Query metadata is not a buffer or texture; only the resolve target is.
                plan.push_buffer(
                    position,
                    *destination,
                    BufferRange {
                        offset: *destination_offset,
                        size: Some(u64::from(*query_count) * QUERY_RESULT_SIZE),
                    },
                    BufferUse::QueryResolveDestination,
                    catalog,
                )?;
            }
            TransferCommand::WriteTimestamp {
                query_set: _query_set,
                query_index: _query_index,
            } => {
                // A timestamp write touches no buffer or texture.
            }
        }
    }
    Ok(())
}

fn texture_copy_access(
    position: CommandPosition,
    view: TextureCopyView,
    size: Extent3d,
    usage: TextureUse,
    catalog: &dyn SubmissionCatalog,
) -> RhiResult<(ResolvedTexture, TextureAccess)> {
    let texture = catalog.resolve_texture(view.texture)?;
    let range = match texture.descriptor.dimension {
        TextureDimension::D1 | TextureDimension::D2 => TextureSubresourceRange {
            base_mip_level: view.mip_level,
            mip_level_count: 1,
            base_array_layer: view.origin.z,
            array_layer_count: size.depth_or_array_layers,
        },
        TextureDimension::D3 => TextureSubresourceRange {
            base_mip_level: view.mip_level,
            mip_level_count: 1,
            base_array_layer: 0,
            array_layer_count: 1,
        },
    };
    let access = TextureAccess {
        position,
        texture: view.texture,
        range,
        aspect: view.aspect,
        usage,
    };
    Ok((texture, access))
}

fn buffer_texture_range(
    layout: BufferDataLayout,
    size: Extent3d,
    texture: &TextureDescriptor,
    aspect: TextureAspect,
) -> BufferRange {
    BufferRange {
        offset: layout.offset,
        size: buffer_texture_footprint(layout, size, texture, aspect),
    }
}

fn buffer_texture_footprint(
    layout: BufferDataLayout,
    size: Extent3d,
    texture: &TextureDescriptor,
    aspect: TextureAspect,
) -> Option<u64> {
    let block_size = texture.format.block_copy_size(aspect)?;
    let (block_width, block_height) = texture.format.block_dimensions();
    let row_blocks = size.width.div_ceil(block_width);
    let image_rows = size.height.div_ceil(block_height);
    let bytes_in_row = row_blocks.checked_mul(block_size)?;
    let bytes_per_row = layout.bytes_per_row.unwrap_or(bytes_in_row);
    let rows_per_image = layout.rows_per_image.unwrap_or(image_rows);
    let prior_images = u64::from(size.depth_or_array_layers.saturating_sub(1))
        .checked_mul(u64::from(rows_per_image))?;
    let prior_rows = prior_images.checked_add(u64::from(image_rows.saturating_sub(1)))?;
    prior_rows
        .checked_mul(u64::from(bytes_per_row))?
        .checked_add(u64::from(bytes_in_row))
}
