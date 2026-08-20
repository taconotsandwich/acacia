use std::borrow::Cow;

use acacia_rhi::{
    BufferDataLayout, Extent3d, RhiError, RhiResult, TextureAspect, TextureCopyView,
    TextureDimension,
};

use super::transfer_formats::copy_block_info;

#[derive(Clone, Copy)]
pub(super) struct TextureBufferCopy {
    pub(super) layout: BufferDataLayout,
    pub(super) size: Extent3d,
    pub(super) origin: acacia_rhi::Origin3d,
    pub(super) mip_level: u32,
    pub(super) aspect: TextureAspect,
    pub(super) bytes_per_row: u64,
    pub(super) bytes_per_image: u64,
    pub(super) minimum_row: u64,
    pub(super) height_blocks: u64,
    pub(super) dimension: TextureDimension,
}

/// Derives the strides and extent Metal's blit encoder needs.
///
/// Every rule about whether the copy is legal at all now lives in
/// `OrderedSubmission::validate`, so this only fills in the strides the caller
/// left implicit and clamps the region down to the logical mip, which is what
/// Metal wants where the portable contract addresses padded blocks.
pub(super) fn texture_copy_layout(
    descriptor: &acacia_rhi::TextureDescriptor,
    view: TextureCopyView,
    layout: BufferDataLayout,
    size: Extent3d,
) -> RhiResult<TextureBufferCopy> {
    let (block_width, block_height, block_bytes) = copy_block_info(descriptor.format, view.aspect)?;
    let size = clamp_to_logical_extent(descriptor, view, size);
    let width_blocks = u64::from(size.width.div_ceil(block_width));
    let height_blocks = u64::from(size.height.div_ceil(block_height));
    let minimum_row = width_blocks * u64::from(block_bytes);
    let bytes_per_row = layout.bytes_per_row.map_or(minimum_row, u64::from);
    let rows_per_image = layout.rows_per_image.map_or(height_blocks, u64::from);
    Ok(TextureBufferCopy {
        layout,
        size,
        origin: view.origin,
        mip_level: view.mip_level,
        aspect: view.aspect,
        bytes_per_row,
        bytes_per_image: bytes_per_row * rows_per_image,
        minimum_row,
        height_blocks,
        dimension: descriptor.dimension,
    })
}

/// Shrinks an accepted copy region to the mip's logical extent.
///
/// A compressed mip is addressed in whole blocks, so a legal copy may name more
/// texels than the level actually has. Metal is handed the real ones.
fn clamp_to_logical_extent(
    descriptor: &acacia_rhi::TextureDescriptor,
    view: TextureCopyView,
    size: Extent3d,
) -> Extent3d {
    let width = (descriptor.size.width >> view.mip_level).max(1);
    let height = (descriptor.size.height >> view.mip_level).max(1);
    Extent3d {
        width: size.width.min(width.saturating_sub(view.origin.x).max(1)),
        height: size.height.min(height.saturating_sub(view.origin.y).max(1)),
        depth_or_array_layers: size.depth_or_array_layers,
    }
}

pub(super) fn repack_texture_upload(
    data: &[u8],
    copy: TextureBufferCopy,
) -> RhiResult<(Cow<'_, [u8]>, TextureBufferCopy)> {
    if (copy.height_blocks <= 1 && copy.size.depth_or_array_layers <= 1)
        || copy.bytes_per_row.is_multiple_of(256)
    {
        return Ok((Cow::Borrowed(data), copy));
    }
    let bytes_per_row = copy
        .minimum_row
        .checked_add(255)
        .map(|value| value & !255)
        .ok_or_else(|| RhiError::InvalidDescriptor {
            object: "write texture",
            reason: "aligned upload row size overflowed".to_string(),
        })?;
    let bytes_per_image = bytes_per_row
        .checked_mul(copy.height_blocks)
        .ok_or_else(|| RhiError::InvalidDescriptor {
            object: "write texture",
            reason: "aligned upload image size overflowed".to_string(),
        })?;
    let layers = u64::from(copy.size.depth_or_array_layers);
    let packed_end = (layers - 1)
        .checked_mul(bytes_per_image)
        .and_then(|value| value.checked_add((copy.height_blocks - 1) * bytes_per_row))
        .and_then(|value| value.checked_add(copy.minimum_row))
        .ok_or_else(|| RhiError::InvalidDescriptor {
            object: "write texture",
            reason: "aligned upload byte range overflowed".to_string(),
        })?;
    let mut packed = vec![
        0;
        usize::try_from(packed_end).map_err(|_| {
            RhiError::ResourceExhausted {
                reason: "aligned texture upload exceeds addressable memory".to_string(),
            }
        })?
    ];
    let row_bytes = usize::try_from(copy.minimum_row).expect("validated Metal row fits usize");
    for layer in 0..layers {
        for row in 0..copy.height_blocks {
            let source_offset =
                copy.layout.offset + layer * copy.bytes_per_image + row * copy.bytes_per_row;
            let destination_offset = layer * bytes_per_image + row * bytes_per_row;
            let source_offset =
                usize::try_from(source_offset).expect("validated source range fits usize");
            let destination_offset = usize::try_from(destination_offset)
                .expect("allocated destination range fits usize");
            packed[destination_offset..destination_offset + row_bytes]
                .copy_from_slice(&data[source_offset..source_offset + row_bytes]);
        }
    }
    let bytes_per_row_u32 =
        u32::try_from(bytes_per_row).map_err(|_| RhiError::InvalidDescriptor {
            object: "write texture",
            reason: "aligned upload row exceeds the RHI layout range".to_string(),
        })?;
    let height_blocks_u32 = u32::try_from(copy.height_blocks).expect("texture extent uses u32");
    Ok((
        Cow::Owned(packed),
        TextureBufferCopy {
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row_u32),
                rows_per_image: Some(height_blocks_u32),
            },
            bytes_per_row,
            bytes_per_image,
            ..copy
        },
    ))
}

#[cfg(test)]
#[path = "../tests/macos/transfer_layout/mod.rs"]
mod tests;
