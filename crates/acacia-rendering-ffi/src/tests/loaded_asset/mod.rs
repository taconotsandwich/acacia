use acacia_core::AssetId;
use acacia_image::{ImageFormat, ImageMip, Texture};
use acacia_loader::handle::{Handle, UntypedHandle};
use acacia_rhi::{AstcBlock, AstcChannel, TextureFormat};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::alloc_asset_handle;
use acacia_scripting_ffi::ffi::asset::acacia_asset_handle_release;
use acacia_scripting_ffi::ffi::asset::loaded::{
    acacia_texture_asset_format, acacia_texture_asset_height, acacia_texture_asset_mip_count,
    acacia_texture_asset_width,
};

fn make_loaded_image_handle(image: Texture) -> u64 {
    let handle = Handle::<Texture>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, image));
    alloc_asset_handle(UntypedHandle::from_typed(&handle))
}

#[test]
fn texture_asset_metadata_reports_format_and_mips() {
    crate::register();
    let handle = make_loaded_image_handle(acacia_image::engine::texture_new(
        4,
        4,
        ImageFormat::Bc7,
        vec![0; 16],
        vec![ImageMip {
            width: 2,
            height: 2,
            data: vec![0; 16],
        }],
    ));

    assert_eq!(acacia_texture_asset_width(handle), 4);
    assert_eq!(acacia_texture_asset_height(handle), 4);
    assert_eq!(
        acacia_texture_asset_format(handle),
        i32::from(TextureFormat::Bc7RgbaUnorm.stable_code())
    );
    assert_eq!(acacia_texture_asset_mip_count(handle), 2);
    assert_eq!(acacia_asset_handle_release(handle), StatusCode::Ok);

    for (image_format, expected) in [
        (ImageFormat::Rgba8, TextureFormat::Rgba8Unorm),
        (
            ImageFormat::Astc4x4,
            TextureFormat::Astc {
                block: AstcBlock::B4x4,
                channel: AstcChannel::Unorm,
            },
        ),
        (ImageFormat::Etc2, TextureFormat::Etc2Rgba8Unorm),
    ] {
        let handle = make_loaded_image_handle(acacia_image::engine::texture_new(
            4,
            4,
            image_format,
            vec![0; 16],
            Vec::new(),
        ));
        assert_eq!(acacia_texture_asset_format(handle), i32::from(expected.stable_code()));
        assert_eq!(acacia_asset_handle_release(handle), StatusCode::Ok);
    }
}
