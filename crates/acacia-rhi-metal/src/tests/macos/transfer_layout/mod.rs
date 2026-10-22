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

fn whole_texture_view() -> TextureCopyView {
    TextureCopyView {
        texture: acacia_rhi::TextureHandle::PLACEHOLDER,
        mip_level: 0,
        origin: acacia_rhi::Origin3d::default(),
        aspect: TextureAspect::All,
    }
}

#[test]
fn physical_compressed_upload_extent_is_clamped_for_metal() {
    let copy = texture_copy_layout(
        &compressed_descriptor(),
        whole_texture_view(),
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(16),
            rows_per_image: None,
        },
        Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    assert_eq!(copy.size.width, 2);
    assert_eq!(copy.size.height, 2);
}

#[test]
fn omitted_strides_default_to_a_tightly_packed_image() {
    let descriptor = acacia_rhi::TextureDescriptor {
        size: Extent3d {
            width: 2,
            height: 1,
            depth_or_array_layers: 1,
        },
        format: acacia_rhi::TextureFormat::Rgba8Unorm,
        ..compressed_descriptor()
    };
    let copy = texture_copy_layout(
        &descriptor,
        whole_texture_view(),
        BufferDataLayout {
            offset: 0,
            bytes_per_row: None,
            rows_per_image: None,
        },
        Extent3d {
            width: 2,
            height: 1,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    assert_eq!(copy.minimum_row, 8);
    assert_eq!(copy.bytes_per_row, 8);
    assert_eq!(copy.bytes_per_image, 8);
    assert_eq!(copy.height_blocks, 1);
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
        dimension: TextureDimension::D2,
    };
    let data: Vec<u8> = (0..16).collect();
    let staged = stage_texture_upload(data.len(), copy).unwrap();
    assert_eq!(staged.copy.bytes_per_row, 256);
    let mut staging = vec![0; staged.len];
    staged.write(&data, &mut staging);
    assert_eq!(&staging[..8], &data[..8]);
    assert_eq!(&staging[256..264], &data[8..]);
}
