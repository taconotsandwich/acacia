use acacia_rhi::{TextureFormatCapabilities, TextureFormatFeatures, TextureUsages};

use super::*;
use crate::timestamp_test_support::Fixture;

/// A device whose only format is sRGB RGBA8, with `allowed_usages`.
fn srgb_rgba8_device(allowed_usages: TextureUsages) -> Fixture {
    Fixture::with_formats(vec![TextureFormatCapabilities {
        format: acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        allowed_usages,
        features: TextureFormatFeatures::empty(),
    }])
}

/// An upload is sampled and has its mips copied in, so it needs the format
/// to allow both usages and creates the texture with exactly those.
#[test]
fn an_upload_needs_and_requests_sampling_and_copy_destination() {
    let image = Texture {
        width: 1,
        height: 1,
        format: ImageFormat::Rgba8,
        data: vec![255; 4],
        mips: Vec::new(),
    };
    let both = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    let device = srgb_rgba8_device(both);
    let descriptor = prepare_upload_descriptor(&device.gpu, &image, TextureColorSpace::Srgb, "upload").unwrap();
    assert_eq!(descriptor.usage, both);
    for missing in [TextureUsages::TEXTURE_BINDING, TextureUsages::COPY_DST] {
        let device = srgb_rgba8_device(both - missing);
        assert!(
            prepare_upload_descriptor(&device.gpu, &image, TextureColorSpace::Srgb, "upload").is_none(),
            "a format without {missing:?}"
        );
    }
}

#[test]
fn rgba8_copy_extent_passes_through_unchanged() {
    let extent = block_aligned_copy_extent(ImageFormat::Rgba8, 1090, 1806);
    assert_eq!(extent.width, 1090);
    assert_eq!(extent.height, 1806);
    assert_eq!(extent.depth_or_array_layers, 1);
}

#[test]
fn bc7_copy_extent_rounds_up_to_block_boundary() {
    let extent = block_aligned_copy_extent(ImageFormat::Bc7, 1090, 1806);
    assert_eq!(extent.width, 1092);
    assert_eq!(extent.height, 1808);
    assert_eq!(extent.depth_or_array_layers, 1);
    let tiny = block_aligned_copy_extent(ImageFormat::Bc7, 3, 1);
    assert_eq!((tiny.width, tiny.height), (4, 4));
}

#[test]
fn image_texture_format_distinguishes_color_spaces() {
    assert_eq!(
        image_texture_format(ImageFormat::Rgba8, TextureColorSpace::Linear),
        acacia_rhi::TextureFormat::Rgba8Unorm
    );
    assert_eq!(
        image_texture_format(ImageFormat::Rgba8, TextureColorSpace::Srgb),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb
    );
    assert_eq!(
        image_texture_format(ImageFormat::Bc7, TextureColorSpace::Srgb),
        acacia_rhi::TextureFormat::Bc7RgbaUnormSrgb
    );
}

#[test]
fn create_rgba8_texture_uses_color_space_format_and_dimensions() {
    let device = Fixture::with_resources();
    let (srgb, _view) = create_rgba8_texture(&device.gpu, "rgba8_srgb", 4, 2, TextureColorSpace::Srgb).unwrap();
    assert_eq!(srgb.format(), acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    assert_eq!((srgb.width(), srgb.height()), (4, 2));

    let (linear, _view) = create_rgba8_texture(&device.gpu, "rgba8_linear", 1, 1, TextureColorSpace::Linear).unwrap();
    assert_eq!(linear.format(), acacia_rhi::TextureFormat::Rgba8Unorm);
    assert_eq!((linear.width(), linear.height()), (1, 1));

    let (layout, extent) = mip_write_layout_and_extent(ImageFormat::Rgba8, 4, 2);
    assert_eq!(layout.bytes_per_row, Some(16));
    assert_eq!(layout.rows_per_image, Some(2));
    assert_eq!((extent.width, extent.height, extent.depth_or_array_layers), (4, 2, 1));
}
