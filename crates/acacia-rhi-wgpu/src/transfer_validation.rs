use acacia_rhi::{
    BufferDataLayout, Extent3d, RhiError, RhiResult, TextureCopyView, TextureDimension,
};

use crate::{
    device::NativeTexture,
    formats::{texture_aspect, texture_format},
};

#[derive(Clone, Copy)]
pub(crate) enum TextureBufferSide {
    Source,
    Destination,
}

pub(crate) fn validate_texture_range(
    texture: &NativeTexture,
    view: TextureCopyView,
    size: Extent3d,
) -> RhiResult<()> {
    if size.width == 0 || size.height == 0 || size.depth_or_array_layers == 0 {
        return Err(invalid("texture copy extent is empty"));
    }
    if view.mip_level >= texture.descriptor.mip_level_count {
        return Err(invalid("texture copy mip level is out of bounds"));
    }
    let format = texture_format(texture.descriptor.format);
    let aspect = texture_aspect(view.aspect);
    if format.aspect_specific_format(aspect).is_none() {
        return Err(invalid("texture copy aspect is invalid for its format"));
    }
    let virtual_extent = wgpu::Extent3d {
        width: (texture.descriptor.size.width >> view.mip_level).max(1),
        height: (texture.descriptor.size.height >> view.mip_level).max(1),
        depth_or_array_layers: if texture.descriptor.dimension == TextureDimension::D3 {
            (texture.descriptor.size.depth_or_array_layers >> view.mip_level).max(1)
        } else {
            texture.descriptor.size.depth_or_array_layers
        },
    };
    let physical_extent = virtual_extent.physical_size(format);
    let exact_xy = format.is_depth_stencil_format() || texture.descriptor.sample_count > 1;
    if exact_xy
        && (view.origin.x != 0
            || view.origin.y != 0
            || size.width != physical_extent.width
            || size.height != physical_extent.height)
    {
        return Err(invalid(
            "depth/stencil and multisampled texture copies require the full mip width and height",
        ));
    }
    if view
        .origin
        .x
        .checked_add(size.width)
        .is_none_or(|end| end > physical_extent.width)
        || view
            .origin
            .y
            .checked_add(size.height)
            .is_none_or(|end| end > physical_extent.height)
        || view
            .origin
            .z
            .checked_add(size.depth_or_array_layers)
            .is_none_or(|end| end > physical_extent.depth_or_array_layers)
    {
        return Err(invalid("texture copy extent is out of bounds"));
    }
    let (block_width, block_height) = format.block_dimensions();
    if !view.origin.x.is_multiple_of(block_width)
        || !view.origin.y.is_multiple_of(block_height)
        || !size.width.is_multiple_of(block_width)
        || !size.height.is_multiple_of(block_height)
    {
        return Err(invalid("texture copy region is not block aligned"));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn validate_texel_layout(
    texture: &NativeTexture,
    texture_view: TextureCopyView,
    layout: BufferDataLayout,
    size: Extent3d,
    available_bytes: u64,
    encoder_copy: bool,
    side: TextureBufferSide,
) -> RhiResult<()> {
    let format = texture_format(texture.descriptor.format);
    let aspect = texture_aspect(texture_view.aspect);
    validate_buffer_copy_format(format, aspect, side)?;
    if texture.descriptor.sample_count != 1 {
        return Err(invalid(
            "buffer-texture copies require a single-sampled texture",
        ));
    }
    let resolved = format
        .aspect_specific_format(aspect)
        .ok_or_else(|| invalid("texture format/aspect is not copyable"))?;
    if matches!(
        resolved,
        wgpu::TextureFormat::Depth24PlusStencil8 | wgpu::TextureFormat::Depth32FloatStencil8
    ) {
        return Err(invalid(
            "buffer-texture copies require exactly one texture aspect",
        ));
    }
    let block_size = format
        .block_copy_size(Some(aspect))
        .ok_or_else(|| invalid("texture format/aspect is not copyable"))?;
    if encoder_copy {
        let offset_alignment = if format.is_depth_stencil_format() {
            4
        } else {
            block_size
        };
        if !layout.offset.is_multiple_of(u64::from(offset_alignment)) {
            return Err(invalid("texel buffer offset is not correctly aligned"));
        }
        if layout
            .bytes_per_row
            .is_some_and(|value| value % wgpu::COPY_BYTES_PER_ROW_ALIGNMENT != 0)
        {
            return Err(invalid(
                "encoder texel copies require 256-byte row alignment",
            ));
        }
    }
    let (block_width, block_height) = format.block_dimensions();
    let row_blocks = size.width.div_ceil(block_width);
    let image_rows = size.height.div_ceil(block_height);
    let bytes_in_row = row_blocks
        .checked_mul(block_size)
        .ok_or_else(|| invalid("texel row size overflows"))?;
    let needs_row_stride = image_rows > 1 || size.depth_or_array_layers > 1;
    let bytes_per_row = match layout.bytes_per_row {
        Some(value) if value >= bytes_in_row => value,
        Some(_) => return Err(invalid("bytes_per_row is smaller than a texel row")),
        None if needs_row_stride => {
            return Err(invalid("multi-row texel copies require bytes_per_row"));
        }
        None => bytes_in_row,
    };
    let rows_per_image = match layout.rows_per_image {
        Some(value) if value >= image_rows => value,
        Some(_) => return Err(invalid("rows_per_image is smaller than the copy height")),
        None if size.depth_or_array_layers > 1 => {
            return Err(invalid("multi-image texel copies require rows_per_image"));
        }
        None => image_rows,
    };
    let prior_images = u64::from(size.depth_or_array_layers.saturating_sub(1))
        .checked_mul(u64::from(rows_per_image))
        .ok_or_else(|| invalid("texel image layout overflows"))?;
    let prior_rows = prior_images
        .checked_add(u64::from(image_rows.saturating_sub(1)))
        .ok_or_else(|| invalid("texel row layout overflows"))?;
    let required_end = prior_rows
        .checked_mul(u64::from(bytes_per_row))
        .and_then(|bytes| bytes.checked_add(u64::from(bytes_in_row)))
        .and_then(|bytes| bytes.checked_add(layout.offset))
        .ok_or_else(|| invalid("texel copy byte range overflows"))?;
    if required_end > available_bytes {
        return Err(invalid("texel copy data or buffer is too short"));
    }
    Ok(())
}

pub(crate) fn validate_texture_to_texture(
    source: &NativeTexture,
    source_view: TextureCopyView,
    destination: &NativeTexture,
    destination_view: TextureCopyView,
    size: Extent3d,
) -> RhiResult<()> {
    let source_format = texture_format(source.descriptor.format);
    let destination_format = texture_format(destination.descriptor.format);
    if source_format.remove_srgb_suffix() != destination_format.remove_srgb_suffix() {
        return Err(invalid(
            "texture-to-texture copy formats are not copy-compatible",
        ));
    }
    if source.descriptor.sample_count != destination.descriptor.sample_count {
        return Err(invalid(
            "texture-to-texture copy sample counts do not match",
        ));
    }
    for (format, view) in [
        (source_format, source_view),
        (destination_format, destination_view),
    ] {
        if format.aspect_specific_format(texture_aspect(view.aspect)) != Some(format) {
            return Err(invalid(
                "texture-to-texture copies must include every format aspect",
            ));
        }
    }
    if source_view.texture == destination_view.texture
        && source_view.mip_level == destination_view.mip_level
    {
        let overlaps = if source.descriptor.dimension == TextureDimension::D3 {
            boxes_overlap(source_view.origin, destination_view.origin, size)
        } else {
            intervals_overlap(
                source_view.origin.z,
                destination_view.origin.z,
                size.depth_or_array_layers,
            )
        };
        if overlaps {
            return Err(invalid(
                "source and destination texture subresources overlap",
            ));
        }
    }
    Ok(())
}

fn boxes_overlap(
    first: acacia_rhi::Origin3d,
    second: acacia_rhi::Origin3d,
    size: Extent3d,
) -> bool {
    intervals_overlap(first.x, second.x, size.width)
        && intervals_overlap(first.y, second.y, size.height)
        && intervals_overlap(first.z, second.z, size.depth_or_array_layers)
}

fn intervals_overlap(first: u32, second: u32, length: u32) -> bool {
    first < second.saturating_add(length) && second < first.saturating_add(length)
}

fn validate_buffer_copy_format(
    format: wgpu::TextureFormat,
    aspect: wgpu::TextureAspect,
    side: TextureBufferSide,
) -> RhiResult<()> {
    use wgpu::{TextureAspect as Aspect, TextureFormat as Format};

    let forbidden = match side {
        TextureBufferSide::Source => {
            format == Format::Depth24Plus
                || (format == Format::Depth24PlusStencil8 && aspect == Aspect::DepthOnly)
        }
        TextureBufferSide::Destination => {
            matches!(format, Format::Depth24Plus | Format::Depth32Float)
                || (matches!(
                    format,
                    Format::Depth24PlusStencil8 | Format::Depth32FloatStencil8
                ) && aspect == Aspect::DepthOnly)
        }
    };
    if forbidden {
        Err(invalid(
            "texture format/aspect is forbidden for this buffer-texture copy direction",
        ))
    } else {
        Ok(())
    }
}

fn invalid(reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object: "compiled frame",
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use acacia_rhi::{Extent3d, Origin3d};

    use super::{boxes_overlap, intervals_overlap};

    #[test]
    fn d3_copy_regions_may_be_adjacent_but_not_overlap() {
        let size = Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 4,
        };
        let origin = Origin3d { x: 0, y: 0, z: 0 };
        assert!(boxes_overlap(origin, Origin3d { x: 3, y: 0, z: 0 }, size));
        assert!(!boxes_overlap(origin, Origin3d { x: 4, y: 0, z: 0 }, size));
        assert!(intervals_overlap(2, 3, 2));
        assert!(!intervals_overlap(2, 4, 2));
    }
}
