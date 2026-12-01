use super::*;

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
