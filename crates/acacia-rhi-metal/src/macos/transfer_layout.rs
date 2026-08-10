use std::borrow::Cow;

use acacia_rhi::{
    BufferDataLayout, Extent3d, RhiError, RhiResult, TextureAspect, TextureCopySide,
    TextureCopyView, TextureDimension,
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
    pub(super) required_end: u64,
    pub(super) dimension: TextureDimension,
}

pub(super) fn texture_copy_layout(
    descriptor: &acacia_rhi::TextureDescriptor,
    view: TextureCopyView,
    layout: BufferDataLayout,
    size: Extent3d,
    available_bytes: u64,
    require_aligned_rows: bool,
    side: TextureCopySide,
) -> RhiResult<TextureBufferCopy> {
    if !descriptor.format.supports_buffer_copy(view.aspect, side) {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "texture format/aspect is forbidden for this buffer-texture copy direction"
                .to_string(),
        });
    }
    let size = normalize_buffer_texture_copy_extent(descriptor, view, size)?;
    let (block_width, block_height, block_bytes) = copy_block_info(descriptor.format, view.aspect)?;
    if !view.origin.x.is_multiple_of(block_width) || !view.origin.y.is_multiple_of(block_height) {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "compressed texture origin is not block-aligned".to_string(),
        });
    }
    let width_blocks = u64::from(size.width.div_ceil(block_width));
    let height_blocks = u64::from(size.height.div_ceil(block_height));
    let minimum_row = width_blocks * u64::from(block_bytes);
    if layout.bytes_per_row.is_none() && (height_blocks > 1 || size.depth_or_array_layers > 1) {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "multi-row texel copies require bytes_per_row".to_string(),
        });
    }
    if layout.rows_per_image.is_none() && size.depth_or_array_layers > 1 {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "multi-image texel copies require rows_per_image".to_string(),
        });
    }
    let bytes_per_row = u64::from(layout.bytes_per_row.unwrap_or(minimum_row as u32));
    let rows_per_image = u64::from(layout.rows_per_image.unwrap_or(height_blocks as u32));
    let offset_alignment = if descriptor.format.is_depth_stencil() {
        4
    } else {
        block_bytes
    };
    if bytes_per_row < minimum_row
        || rows_per_image < height_blocks
        || !bytes_per_row.is_multiple_of(u64::from(block_bytes))
        || !layout.offset.is_multiple_of(u64::from(offset_alignment))
        || require_aligned_rows
            && layout
                .bytes_per_row
                .is_some_and(|value| !value.is_multiple_of(256))
    {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "buffer row layout is too small or misaligned".to_string(),
        });
    }
    let bytes_per_image =
        bytes_per_row
            .checked_mul(rows_per_image)
            .ok_or_else(|| RhiError::InvalidDescriptor {
                object: "texture copy",
                reason: "image stride overflowed".to_string(),
            })?;
    let layers = u64::from(size.depth_or_array_layers);
    let tail = if layers == 0 || height_blocks == 0 {
        0
    } else {
        (layers - 1)
            .checked_mul(bytes_per_image)
            .and_then(|value| value.checked_add((height_blocks - 1) * bytes_per_row))
            .and_then(|value| value.checked_add(minimum_row))
            .ok_or_else(|| RhiError::InvalidDescriptor {
                object: "texture copy",
                reason: "copy byte range overflowed".to_string(),
            })?
    };
    let required_end =
        layout
            .offset
            .checked_add(tail)
            .ok_or_else(|| RhiError::InvalidDescriptor {
                object: "texture copy",
                reason: "copy byte range overflowed".to_string(),
            })?;
    if required_end > available_bytes {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "buffer data does not cover the copy".to_string(),
        });
    }
    Ok(TextureBufferCopy {
        layout,
        size,
        origin: view.origin,
        mip_level: view.mip_level,
        aspect: view.aspect,
        bytes_per_row,
        bytes_per_image,
        minimum_row,
        height_blocks,
        required_end,
        dimension: descriptor.dimension,
    })
}

fn normalize_buffer_texture_copy_extent(
    descriptor: &acacia_rhi::TextureDescriptor,
    view: TextureCopyView,
    size: Extent3d,
) -> RhiResult<Extent3d> {
    if view.mip_level >= descriptor.mip_level_count || descriptor.sample_count != 1 {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "texture mip or sample count is unsupported".to_string(),
        });
    }
    let width = (descriptor.size.width >> view.mip_level).max(1);
    let height = (descriptor.size.height >> view.mip_level).max(1);
    let depth = if descriptor.dimension == TextureDimension::D3 {
        (descriptor.size.depth_or_array_layers >> view.mip_level).max(1)
    } else {
        descriptor.size.depth_or_array_layers
    };
    let (block_width, block_height, _) = copy_block_info(descriptor.format, view.aspect)?;
    let physical_width = width.div_ceil(block_width) * block_width;
    let physical_height = height.div_ceil(block_height) * block_height;
    if descriptor.format.is_depth_stencil()
        && (view.origin.x != 0
            || view.origin.y != 0
            || size.width != physical_width
            || size.height != physical_height)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "depth/stencil copies require the full mip width and height".to_string(),
        });
    }
    if size.width == 0
        || size.height == 0
        || size.depth_or_array_layers == 0
        || !view.origin.x.is_multiple_of(block_width)
        || !view.origin.y.is_multiple_of(block_height)
        || !size.width.is_multiple_of(block_width)
        || !size.height.is_multiple_of(block_height)
        || view
            .origin
            .x
            .checked_add(size.width)
            .is_none_or(|end| end > physical_width)
        || view
            .origin
            .y
            .checked_add(size.height)
            .is_none_or(|end| end > physical_height)
        || view.origin.x >= width
        || view.origin.y >= height
        || view
            .origin
            .z
            .checked_add(size.depth_or_array_layers)
            .is_none_or(|end| end > depth)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "buffer-texture copy extent is out of bounds or not block-aligned".to_string(),
        });
    }
    Ok(Extent3d {
        width: size.width.min(width - view.origin.x),
        height: size.height.min(height - view.origin.y),
        depth_or_array_layers: size.depth_or_array_layers,
    })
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
    let required_end = (layers - 1)
        .checked_mul(bytes_per_image)
        .and_then(|value| value.checked_add((copy.height_blocks - 1) * bytes_per_row))
        .and_then(|value| value.checked_add(copy.minimum_row))
        .ok_or_else(|| RhiError::InvalidDescriptor {
            object: "write texture",
            reason: "aligned upload byte range overflowed".to_string(),
        })?;
    let mut packed = vec![
        0;
        usize::try_from(required_end).map_err(|_| {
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
            required_end,
            ..copy
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compressed_descriptor() -> acacia_rhi::TextureDescriptor {
        acacia_rhi::TextureDescriptor {
            label: None,
            size: Extent3d {
                width: 2,
                height: 2,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: acacia_rhi::TextureFormat::Astc {
                block: acacia_rhi::AstcBlock::B4x4,
                channel: acacia_rhi::AstcChannel::UnormSrgb,
            },
            usage: acacia_rhi::TextureUsages::COPY_DST,
            memory: acacia_rhi::MemoryIntent::GpuOnly,
            view_formats: Vec::new(),
        }
    }

    #[test]
    fn physical_compressed_upload_extent_is_clamped_for_metal() {
        let normalized = normalize_buffer_texture_copy_extent(
            &compressed_descriptor(),
            TextureCopyView {
                texture: acacia_rhi::TextureHandle::PLACEHOLDER,
                mip_level: 0,
                origin: acacia_rhi::Origin3d::default(),
                aspect: TextureAspect::All,
            },
            Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
        assert_eq!(normalized.width, 2);
        assert_eq!(normalized.height, 2);
    }

    #[test]
    fn compressed_upload_extent_must_describe_complete_blocks() {
        let result = normalize_buffer_texture_copy_extent(
            &compressed_descriptor(),
            TextureCopyView {
                texture: acacia_rhi::TextureHandle::PLACEHOLDER,
                mip_level: 0,
                origin: acacia_rhi::Origin3d::default(),
                aspect: TextureAspect::All,
            },
            Extent3d {
                width: 2,
                height: 2,
                depth_or_array_layers: 1,
            },
        );
        assert!(result.is_err());
    }

    fn color_descriptor(width: u32, height: u32) -> acacia_rhi::TextureDescriptor {
        acacia_rhi::TextureDescriptor {
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: acacia_rhi::TextureFormat::Rgba8Unorm,
            ..compressed_descriptor()
        }
    }

    fn whole_texture_view() -> TextureCopyView {
        TextureCopyView {
            texture: acacia_rhi::TextureHandle::PLACEHOLDER,
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: TextureAspect::All,
        }
    }

    #[test]
    fn multi_row_copies_require_an_explicit_row_stride() {
        // Metal derived a tight stride when the caller omitted one; wgpu has
        // always demanded the caller state it once the copy spans rows.
        let descriptor = color_descriptor(2, 2);
        let view = whole_texture_view();
        let size = Extent3d {
            width: 2,
            height: 2,
            depth_or_array_layers: 1,
        };
        let derived = BufferDataLayout {
            offset: 0,
            bytes_per_row: None,
            rows_per_image: None,
        };
        assert!(texture_copy_layout(
            &descriptor,
            view,
            derived,
            size,
            4096,
            false,
            TextureCopySide::Destination,
        )
        .is_err());
        let stated = BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(8),
            rows_per_image: Some(2),
        };
        assert!(texture_copy_layout(
            &descriptor,
            view,
            stated,
            size,
            4096,
            false,
            TextureCopySide::Destination,
        )
        .is_ok());
    }

    #[test]
    fn encoder_copies_require_256_byte_rows_even_for_one_row() {
        // Metal only demanded 256-byte rows once a copy spanned more than one
        // row; wgpu-core rejects any stated stride that is not aligned.
        let descriptor = color_descriptor(2, 1);
        let view = whole_texture_view();
        let size = Extent3d {
            width: 2,
            height: 1,
            depth_or_array_layers: 1,
        };
        let layout = BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(8),
            rows_per_image: None,
        };
        assert!(texture_copy_layout(
            &descriptor,
            view,
            layout,
            size,
            4096,
            true,
            TextureCopySide::Destination,
        )
        .is_err());
        assert!(texture_copy_layout(
            &descriptor,
            view,
            layout,
            size,
            4096,
            false,
            TextureCopySide::Destination,
        )
        .is_ok());
    }

    #[test]
    fn depth32float_may_be_read_into_a_buffer_but_not_written_from_one() {
        let descriptor = acacia_rhi::TextureDescriptor {
            format: acacia_rhi::TextureFormat::Depth32Float,
            ..color_descriptor(2, 1)
        };
        let view = whole_texture_view();
        let size = Extent3d {
            width: 2,
            height: 1,
            depth_or_array_layers: 1,
        };
        let layout = BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(256),
            rows_per_image: None,
        };
        assert!(texture_copy_layout(
            &descriptor,
            view,
            layout,
            size,
            4096,
            true,
            TextureCopySide::Source,
        )
        .is_ok());
        assert!(texture_copy_layout(
            &descriptor,
            view,
            layout,
            size,
            4096,
            true,
            TextureCopySide::Destination,
        )
        .is_err());
    }

    #[test]
    fn depth_buffer_copies_must_cover_the_whole_mip() {
        let descriptor = acacia_rhi::TextureDescriptor {
            format: acacia_rhi::TextureFormat::Depth32Float,
            ..color_descriptor(4, 1)
        };
        let view = whole_texture_view();
        let layout = BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(256),
            rows_per_image: None,
        };
        assert!(texture_copy_layout(
            &descriptor,
            view,
            layout,
            Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
            4096,
            true,
            TextureCopySide::Source,
        )
        .is_err());
    }

    #[test]
    fn tightly_packed_upload_rows_are_repacked_for_metal_blits() {
        let copy = TextureBufferCopy {
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(8),
                rows_per_image: Some(2),
            },
            size: Extent3d {
                width: 2,
                height: 2,
                depth_or_array_layers: 1,
            },
            origin: acacia_rhi::Origin3d { x: 0, y: 0, z: 0 },
            mip_level: 0,
            aspect: TextureAspect::All,
            bytes_per_row: 8,
            bytes_per_image: 16,
            minimum_row: 8,
            height_blocks: 2,
            required_end: 16,
            dimension: TextureDimension::D2,
        };
        let data: Vec<u8> = (0..16).collect();
        let (packed, aligned) = repack_texture_upload(&data, copy).unwrap();
        assert_eq!(aligned.bytes_per_row, 256);
        assert_eq!(&packed[..8], &data[..8]);
        assert_eq!(&packed[256..264], &data[8..]);
    }
}
