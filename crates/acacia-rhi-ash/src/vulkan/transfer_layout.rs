use acacia_rhi::{
    BufferDataLayout, Extent3d, RhiError, RhiResult, TextureCopyView, TextureDescriptor,
    TextureDimension,
};
use ash::vk;

use super::mappings;

pub(super) fn buffer_image_copy(
    descriptor: &TextureDescriptor,
    view: TextureCopyView,
    layout: BufferDataLayout,
    size: Extent3d,
) -> RhiResult<vk::BufferImageCopy> {
    let block_bytes = descriptor
        .format
        .block_copy_size(view.aspect)
        .ok_or_else(|| layout_error("texture format/aspect has no buffer-copy block size"))?;
    let (block_width, block_height) = descriptor.format.block_dimensions();
    let buffer_row_length = layout.bytes_per_row.map_or(Ok(0), |bytes_per_row| {
        if !bytes_per_row.is_multiple_of(block_bytes) {
            return Err(layout_error(
                "buffer row stride is not a whole number of format blocks",
            ));
        }
        bytes_per_row
            .checked_div(block_bytes)
            .and_then(|blocks| blocks.checked_mul(block_width))
            .ok_or_else(|| layout_error("buffer row length conversion overflowed"))
    })?;
    let buffer_image_height = layout.rows_per_image.map_or(Ok(0), |rows_per_image| {
        rows_per_image
            .checked_mul(block_height)
            .ok_or_else(|| layout_error("buffer image height conversion overflowed"))
    })?;
    let extent = logical_copy_extent(descriptor, view, size);
    Ok(vk::BufferImageCopy::default()
        .buffer_offset(layout.offset)
        .buffer_row_length(buffer_row_length)
        .buffer_image_height(buffer_image_height)
        .image_subresource(image_subresource(
            descriptor.dimension,
            descriptor,
            view,
            size,
        ))
        .image_offset(image_offset(descriptor.dimension, view)?)
        .image_extent(image_extent(descriptor.dimension, extent)))
}

pub(super) fn image_copy(
    source: &TextureDescriptor,
    source_view: TextureCopyView,
    destination: &TextureDescriptor,
    destination_view: TextureCopyView,
    size: Extent3d,
) -> RhiResult<vk::ImageCopy> {
    let source_extent = logical_copy_extent(source, source_view, size);
    let destination_extent = logical_copy_extent(destination, destination_view, size);
    let extent = Extent3d {
        width: source_extent.width.min(destination_extent.width),
        height: source_extent.height.min(destination_extent.height),
        depth_or_array_layers: source_extent
            .depth_or_array_layers
            .min(destination_extent.depth_or_array_layers),
    };
    Ok(vk::ImageCopy::default()
        .src_subresource(image_subresource(
            source.dimension,
            source,
            source_view,
            extent,
        ))
        .src_offset(image_offset(source.dimension, source_view)?)
        .dst_subresource(image_subresource(
            destination.dimension,
            destination,
            destination_view,
            extent,
        ))
        .dst_offset(image_offset(destination.dimension, destination_view)?)
        .extent(image_extent_for_pair(
            source.dimension,
            destination.dimension,
            extent,
        )))
}

fn image_subresource(
    dimension: TextureDimension,
    descriptor: &TextureDescriptor,
    view: TextureCopyView,
    size: Extent3d,
) -> vk::ImageSubresourceLayers {
    let (base_array_layer, layer_count) = if dimension == TextureDimension::D3 {
        (0, 1)
    } else {
        (view.origin.z, size.depth_or_array_layers)
    };
    vk::ImageSubresourceLayers::default()
        .aspect_mask(mappings::image_aspects(descriptor.format, view.aspect))
        .mip_level(view.mip_level)
        .base_array_layer(base_array_layer)
        .layer_count(layer_count)
}

fn image_offset(dimension: TextureDimension, view: TextureCopyView) -> RhiResult<vk::Offset3D> {
    Ok(vk::Offset3D {
        x: coordinate(view.origin.x)?,
        y: coordinate(view.origin.y)?,
        z: if dimension == TextureDimension::D3 {
            coordinate(view.origin.z)?
        } else {
            0
        },
    })
}

fn coordinate(value: u32) -> RhiResult<i32> {
    i32::try_from(value).map_err(|_| layout_error("texture copy origin exceeds Vulkan i32"))
}

fn image_extent(dimension: TextureDimension, size: Extent3d) -> vk::Extent3D {
    vk::Extent3D {
        width: size.width,
        height: if dimension == TextureDimension::D1 {
            1
        } else {
            size.height
        },
        depth: if dimension == TextureDimension::D3 {
            size.depth_or_array_layers
        } else {
            1
        },
    }
}

fn image_extent_for_pair(
    source: TextureDimension,
    destination: TextureDimension,
    size: Extent3d,
) -> vk::Extent3D {
    let dimension = if source == TextureDimension::D3 || destination == TextureDimension::D3 {
        TextureDimension::D3
    } else if source == TextureDimension::D2 || destination == TextureDimension::D2 {
        TextureDimension::D2
    } else {
        TextureDimension::D1
    };
    image_extent(dimension, size)
}

fn logical_copy_extent(
    descriptor: &TextureDescriptor,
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

fn layout_error(reason: &'static str) -> RhiError {
    RhiError::InvalidDescriptor {
        object: "Vulkan transfer layout",
        reason: reason.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use acacia_rhi::{
        AstcBlock, AstcChannel, MemoryIntent, Origin3d, TextureAspect, TextureFormat,
        TextureHandle, TextureUsages,
    };

    use super::*;

    fn descriptor(format: TextureFormat) -> TextureDescriptor {
        TextureDescriptor {
            label: None,
            size: Extent3d {
                width: 32,
                height: 32,
                depth_or_array_layers: 4,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::COPY_DST,
            memory: MemoryIntent::GpuOnly,
            view_formats: Vec::new(),
        }
    }

    fn view() -> TextureCopyView {
        TextureCopyView {
            texture: TextureHandle::PLACEHOLDER,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        }
    }

    #[test]
    fn tightly_packed_layout_uses_vulkan_zero_strides() {
        let copy = buffer_image_copy(
            &descriptor(TextureFormat::Rgba8Unorm),
            view(),
            BufferDataLayout {
                offset: 16,
                bytes_per_row: None,
                rows_per_image: None,
            },
            Extent3d {
                width: 4,
                height: 1,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();

        assert_eq!(copy.buffer_offset, 16);
        assert_eq!(copy.buffer_row_length, 0);
        assert_eq!(copy.buffer_image_height, 0);
    }

    #[test]
    fn compressed_non_default_strides_convert_blocks_back_to_texels() {
        let format = TextureFormat::Astc {
            block: AstcBlock::B4x4,
            channel: AstcChannel::Unorm,
        };
        let copy = buffer_image_copy(
            &descriptor(format),
            view(),
            BufferDataLayout {
                offset: 32,
                bytes_per_row: Some(64),
                rows_per_image: Some(3),
            },
            Extent3d {
                width: 8,
                height: 8,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();

        assert_eq!(copy.buffer_row_length, 16);
        assert_eq!(copy.buffer_image_height, 12);
        assert_eq!(copy.image_extent.width, 8);
        assert_eq!(copy.image_extent.height, 8);
    }
}
