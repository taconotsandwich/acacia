use super::*;
use acacia_image::ImageFormat;

#[test]
fn rgba8_copy_extent_passes_through_unchanged() {
    let extent = acacia_render::texture_upload::block_aligned_copy_extent(ImageFormat::Rgba8, 1090, 1806);
    assert_eq!(extent.width, 1090);
    assert_eq!(extent.height, 1806);
    assert_eq!(extent.depth_or_array_layers, 1);
}

#[test]
fn normal_upload_uses_linear_texture_formats() {
    assert_eq!(
        acacia_render::texture_upload::image_texture_format(ImageFormat::Rgba8, TextureColorSpace::Linear),
        acacia_rhi::TextureFormat::Rgba8Unorm
    );
    assert_eq!(
        acacia_render::texture_upload::image_texture_format(ImageFormat::Rgba8, TextureColorSpace::Srgb),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb
    );
}

#[test]
fn atlas_upload_registration_initializes_normal_bindings() {
    let mut app = App::new();
    register_atlas_upload_system(&mut app);
    assert!(app.world.get_resource::<SpriteAtlasTextures>().is_some());
    assert!(app.world.get_resource::<SpriteNormalMapBindings>().is_some());
    assert!(app.world.get_resource::<SpriteAtlasUploadScratch>().is_some());
}

#[test]
fn bc7_copy_extent_rounds_up_to_block_boundary() {
    // Real-world case from a 2180x3612 BC7 atlas: mip 1 = 1090x1806,
    // neither dim is a multiple of 4, so wgpu's write_texture rejects
    // the copy unless we round up.
    let extent = acacia_render::texture_upload::block_aligned_copy_extent(ImageFormat::Bc7, 1090, 1806);
    assert_eq!(extent.width, 1092);
    assert_eq!(extent.height, 1808);
    assert_eq!(extent.width % 4, 0);
    assert_eq!(extent.height % 4, 0);
}

#[test]
fn bc7_copy_extent_below_block_size_rounds_up_to_block() {
    // The smallest mip levels (1x1, 2x2, 3x3) of a BC7 chain all collapse
    // into a single 4x4 block of compressed data.
    for (w, h) in [(1u32, 1u32), (2, 2), (3, 3), (4, 4)] {
        let extent = acacia_render::texture_upload::block_aligned_copy_extent(ImageFormat::Bc7, w, h);
        assert_eq!(extent.width, 4, "w={w}");
        assert_eq!(extent.height, 4, "h={h}");
    }
}

#[test]
fn bc7_copy_extent_already_aligned_passes_through() {
    let extent = acacia_render::texture_upload::block_aligned_copy_extent(ImageFormat::Bc7, 2180, 3612);
    assert_eq!(extent.width, 2180);
    assert_eq!(extent.height, 3612);
}

#[test]
fn astc4x4_and_etc2_use_4x4_blocks() {
    for format in [ImageFormat::Astc4x4, ImageFormat::Etc2] {
        let extent = acacia_render::texture_upload::block_aligned_copy_extent(format, 1090, 1806);
        assert_eq!(extent.width, 1092, "format={format:?}");
        assert_eq!(extent.height, 1808, "format={format:?}");
    }
}

#[test]
fn atlas_cache_is_nonempty_after_inserting_a_texture() {
    let mut cache = SpriteAtlasTextures::new();
    let atlas = AssetId::new();
    assert!(cache.is_empty());
    assert_eq!(cache.len(), 0);

    cache.insert(atlas, GpuTextureId::PLACEHOLDER);

    assert!(!cache.is_empty());
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.get(atlas), Some(GpuTextureId::PLACEHOLDER));
}
