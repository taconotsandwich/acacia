use super::*;
use acacia_core::{AssetId, TextureColorSpace};
use acacia_image::{ImageFormat, ImageLoader};
use acacia_loader::{AssetLoader, LoadContext};
use image::{ExtendedColorType, ImageEncoder};

#[test]
fn packed_lobe_alpha_does_not_premultiply_color_channels() {
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&[211, 127, 63, 37], 1, 1, ExtendedColorType::Rgba8)
        .unwrap();
    let target = ImportTarget::standard("macos", acacia_asset::ImportRole::Client).unwrap();
    let encoded = AtexTextureEncoder::from_target(&target)
        .encode(TextureEncodeRequest {
            preserve_channels: true,
            bytes: &png,
            color_space: TextureColorSpace::Srgb,
            suggested_name: None,
        })
        .unwrap();
    let mut ctx = LoadContext::new(AssetId::new());
    ctx.extension = Some("acaciadata".to_string());
    let texture = ImageLoader.load(&encoded.bytes, &mut ctx).unwrap();
    assert_eq!(acacia_image::engine::texture_format(&texture), ImageFormat::Rgba8);
    assert_eq!(acacia_image::engine::texture_data(&texture), [211, 127, 63, 37]);
}
