use acacia_rhi::{
    AstcBlock, AstcChannel, MemoryIntent, Origin3d, TextureAspect, TextureFormat, TextureHandle, TextureUsages,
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

#[test]
fn logical_copy_extent_shifts_mip_dimensions_and_subsamples_planes() {
    let mip_view = TextureCopyView { mip_level: 1, ..view() };
    let mip_extent = logical_copy_extent(
        &TextureDescriptor {
            mip_level_count: 2,
            ..descriptor(TextureFormat::Rgba8Unorm)
        },
        mip_view,
        Extent3d {
            width: 32,
            height: 32,
            depth_or_array_layers: 1,
        },
    );
    assert_eq!(mip_extent.width, 16);
    assert_eq!(mip_extent.height, 16);

    let chroma_view = TextureCopyView {
        aspect: TextureAspect::Plane1,
        ..view()
    };
    let chroma_extent = logical_copy_extent(
        &descriptor(TextureFormat::Nv12),
        chroma_view,
        Extent3d {
            width: 32,
            height: 32,
            depth_or_array_layers: 1,
        },
    );
    assert_eq!(chroma_extent.width, 16);
    assert_eq!(chroma_extent.height, 16);
}
