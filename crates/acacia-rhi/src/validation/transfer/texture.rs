use crate::{
    BufferDataLayout, CommandValidationError, Extent3d, Origin3d, RhiResult, TextureAspect, TextureCopySide,
    TextureCopyView, TextureDescriptor, TextureDimension,
};

use super::super::common::invalid;

/// Whether two regions of one texture subresource share any texel.
///
/// A 3D texture copies a box, so all three axes have to overlap for the regions
/// to collide. Every other dimension copies whole layers, so only the layer
/// interval matters and the x/y origins are free to differ.
#[must_use]
pub fn texture_copy_regions_overlap(
    dimension: TextureDimension,
    source: Origin3d,
    destination: Origin3d,
    size: Extent3d,
) -> bool {
    if dimension == TextureDimension::D3 {
        intervals_overlap(source.x, destination.x, size.width)
            && intervals_overlap(source.y, destination.y, size.height)
            && intervals_overlap(source.z, destination.z, size.depth_or_array_layers)
    } else {
        intervals_overlap(source.z, destination.z, size.depth_or_array_layers)
    }
}

fn intervals_overlap(first: u32, second: u32, length: u32) -> bool {
    first < second.saturating_add(length) && second < first.saturating_add(length)
}

/// The extent of one mip level of the selected plane, padded out to whole
/// blocks.
///
/// A compressed mip smaller than one block still occupies a whole block, and
/// copies address that padded region rather than the logical one. A
/// subsampled plane has fewer texels than the texture's extent, and copies
/// address the plane's own texels.
fn physical_mip_extent(descriptor: &TextureDescriptor, mip_level: u32, aspect: TextureAspect) -> Extent3d {
    let (block_width, block_height) = descriptor.format.block_dimensions();
    let (across, down) = descriptor.format.plane_subsampling(aspect);
    let width = (descriptor.size.width >> mip_level).max(1).div_ceil(across);
    let height = (descriptor.size.height >> mip_level).max(1).div_ceil(down);
    Extent3d {
        width: width.div_ceil(block_width) * block_width,
        height: height.div_ceil(block_height) * block_height,
        depth_or_array_layers: if descriptor.dimension == TextureDimension::D3 {
            (descriptor.size.depth_or_array_layers >> mip_level).max(1)
        } else {
            descriptor.size.depth_or_array_layers
        },
    }
}

pub(super) fn validate_texture_range(
    operation: usize,
    command: Option<usize>,
    descriptor: &TextureDescriptor,
    view: TextureCopyView,
    size: Extent3d,
) -> RhiResult<()> {
    if size.width == 0 || size.height == 0 || size.depth_or_array_layers == 0 {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::EmptyTextureCopyExtent { size },
        ));
    }
    if view.mip_level >= descriptor.mip_level_count {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::TextureCopyMipLevelOutOfBounds {
                mip_level: view.mip_level,
                mip_level_count: descriptor.mip_level_count,
            },
        ));
    }
    if !descriptor.format.supports_aspect(view.aspect) {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::InvalidTextureCopyAspect {
                format: descriptor.format,
                aspect: view.aspect,
            },
        ));
    }
    let physical = physical_mip_extent(descriptor, view.mip_level, view.aspect);
    if (descriptor.format.is_depth_stencil() || descriptor.sample_count > 1)
        && (view.origin.x != 0 || view.origin.y != 0 || size.width != physical.width || size.height != physical.height)
    {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::PartialDepthStencilOrMultisampledCopy {
                format: descriptor.format,
                sample_count: descriptor.sample_count,
                origin: view.origin,
                size,
                mip_extent: physical,
            },
        ));
    }
    if view
        .origin
        .x
        .checked_add(size.width)
        .is_none_or(|end| end > physical.width)
        || view
            .origin
            .y
            .checked_add(size.height)
            .is_none_or(|end| end > physical.height)
        || view
            .origin
            .z
            .checked_add(size.depth_or_array_layers)
            .is_none_or(|end| end > physical.depth_or_array_layers)
    {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::TextureCopyExtentOutOfBounds {
                origin: view.origin,
                size,
                mip_extent: physical,
            },
        ));
    }
    let (block_width, block_height) = descriptor.format.block_dimensions();
    if !view.origin.x.is_multiple_of(block_width)
        || !view.origin.y.is_multiple_of(block_height)
        || !size.width.is_multiple_of(block_width)
        || !size.height.is_multiple_of(block_height)
    {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::TextureCopyNotBlockAligned {
                format: descriptor.format,
                block_width,
                block_height,
            },
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn validate_texel_layout(
    operation: usize,
    command: Option<usize>,
    descriptor: &TextureDescriptor,
    view: TextureCopyView,
    layout: BufferDataLayout,
    size: Extent3d,
    available_bytes: u64,
    encoder_copy: bool,
    side: TextureCopySide,
) -> RhiResult<()> {
    if !descriptor.format.supports_buffer_copy(view.aspect, side) {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::UnsupportedBufferTextureCopyDirection {
                format: descriptor.format,
                aspect: view.aspect,
                side,
            },
        ));
    }
    if descriptor.sample_count != 1 {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::MultisampledBufferTextureCopy {
                sample_count: descriptor.sample_count,
            },
        ));
    }
    // A combined depth-stencil format has no whole-texel copy footprint, so
    // selecting `All` here fails the lookup: a buffer-texture copy always names
    // exactly one plane.
    let block_size = descriptor.format.block_copy_size(view.aspect).ok_or_else(|| {
        invalid(
            operation,
            command,
            CommandValidationError::UncopyableTextureFormatAspect {
                format: descriptor.format,
                aspect: view.aspect,
            },
        )
    })?;
    let offset_alignment = if descriptor.format.is_depth_stencil() {
        4
    } else {
        block_size
    };
    if !layout.offset.is_multiple_of(u64::from(offset_alignment)) {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::TexelBufferOffsetUnaligned {
                offset: layout.offset,
                alignment: offset_alignment,
            },
        ));
    }
    if let Some(bytes_per_row) = layout.bytes_per_row
        && !bytes_per_row.is_multiple_of(block_size)
    {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::BytesPerRowNotBlockMultiple {
                bytes_per_row,
                block_size,
            },
        ));
    }
    if encoder_copy
        && let Some(bytes_per_row) = layout.bytes_per_row
        && !bytes_per_row.is_multiple_of(crate::COPY_BYTES_PER_ROW_ALIGNMENT)
    {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::BytesPerRowUnaligned {
                bytes_per_row,
                alignment: crate::COPY_BYTES_PER_ROW_ALIGNMENT,
            },
        ));
    }
    let (block_width, block_height) = descriptor.format.block_dimensions();
    let row_blocks = size.width.div_ceil(block_width);
    let image_rows = size.height.div_ceil(block_height);
    let bytes_in_row = row_blocks.checked_mul(block_size).ok_or_else(|| {
        invalid(
            operation,
            command,
            CommandValidationError::TexelRowSizeOverflow { row_blocks, block_size },
        )
    })?;
    let bytes_per_row = match layout.bytes_per_row {
        Some(value) if value >= bytes_in_row => value,
        Some(value) => {
            return Err(invalid(
                operation,
                command,
                CommandValidationError::BytesPerRowTooSmall {
                    bytes_per_row: value,
                    minimum: bytes_in_row,
                },
            ));
        }
        None if image_rows > 1 || size.depth_or_array_layers > 1 => {
            return Err(invalid(operation, command, CommandValidationError::MissingBytesPerRow));
        }
        None => bytes_in_row,
    };
    let rows_per_image = match layout.rows_per_image {
        Some(value) if value >= image_rows => value,
        Some(value) => {
            return Err(invalid(
                operation,
                command,
                CommandValidationError::RowsPerImageTooSmall {
                    rows_per_image: value,
                    minimum: image_rows,
                },
            ));
        }
        None if size.depth_or_array_layers > 1 => {
            return Err(invalid(operation, command, CommandValidationError::MissingRowsPerImage));
        }
        None => image_rows,
    };
    let prior_images = u64::from(size.depth_or_array_layers.saturating_sub(1))
        .checked_mul(u64::from(rows_per_image))
        .ok_or_else(|| invalid(operation, command, CommandValidationError::TexelImageLayoutOverflow))?;
    let prior_rows = prior_images
        .checked_add(u64::from(image_rows.saturating_sub(1)))
        .ok_or_else(|| invalid(operation, command, CommandValidationError::TexelRowLayoutOverflow))?;
    let required_end = prior_rows
        .checked_mul(u64::from(bytes_per_row))
        .and_then(|bytes| bytes.checked_add(u64::from(bytes_in_row)))
        .and_then(|bytes| bytes.checked_add(layout.offset))
        .ok_or_else(|| invalid(operation, command, CommandValidationError::TexelCopyByteRangeOverflow))?;
    if required_end > available_bytes {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::TexelCopyBufferTooShort {
                required_bytes: required_end,
                available_bytes,
            },
        ));
    }
    Ok(())
}

pub(super) fn validate_texture_to_texture(
    operation: usize,
    command: Option<usize>,
    source: &TextureDescriptor,
    source_view: TextureCopyView,
    destination: &TextureDescriptor,
    destination_view: TextureCopyView,
    size: Extent3d,
) -> RhiResult<()> {
    if !source.format.is_copy_compatible_with(destination.format) {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::IncompatibleTextureCopyFormats {
                source_format: source.format,
                destination_format: destination.format,
            },
        ));
    }
    if source.sample_count != destination.sample_count {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::TextureCopySampleCountMismatch {
                source_samples: source.sample_count,
                destination_samples: destination.sample_count,
            },
        ));
    }
    if source.format.is_multi_planar() {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::MultiPlanarTextureToTextureCopy { format: source.format },
        ));
    }
    for (descriptor, view) in [(source, source_view), (destination, destination_view)] {
        if !descriptor.format.aspect_is_whole_format(view.aspect) {
            return Err(invalid(
                operation,
                command,
                CommandValidationError::PartialAspectTextureToTextureCopy {
                    format: descriptor.format,
                    aspect: view.aspect,
                },
            ));
        }
    }
    if source_view.texture == destination_view.texture
        && source_view.mip_level == destination_view.mip_level
        && texture_copy_regions_overlap(source.dimension, source_view.origin, destination_view.origin, size)
    {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::OverlappingTextureCopy {
                mip_level: source_view.mip_level,
            },
        ));
    }
    Ok(())
}
