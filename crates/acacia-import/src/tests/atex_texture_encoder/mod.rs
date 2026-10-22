use super::*;
use crate::image_importer::ImageImporter;
use acacia_asset::Importer;
use acacia_core::AssetId;
use acacia_image::{ImageFormat, ImageLoader};
use acacia_loader::{AssetLoader, LoadContext};
use image::{ExtendedColorType, ImageEncoder};
use std::fs;
use std::path::PathBuf;

fn make_temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("acacia-atex-enc-{}", AssetId::new()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// A varied opaque RGBA PNG so BC7 exercises real partition search rather
/// than the single-colour fast path.
fn varied_png(width: u32, height: u32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&[
                (x.wrapping_mul(37)) as u8,
                (y.wrapping_mul(53)) as u8,
                (x.wrapping_add(y).wrapping_mul(29)) as u8,
                255,
            ]);
        }
    }
    let mut buf = Vec::new();
    image::codecs::png::PngEncoder::new(&mut buf)
        .write_image(&pixels, width, height, ExtendedColorType::Rgba8)
        .expect("encode png");
    buf
}

/// Run the standalone image importer over `png` with the same effective
/// settings the encoder derives, and return the written ATEX bytes.
fn standalone_atex(png: &[u8], target: &ImportTarget, space: InputColorSpace) -> Vec<u8> {
    let source_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let source = source_dir.join("texture.png");
    fs::write(&source, png).expect("write source png");

    let importer = ImageImporter;
    let mut root = importer.settings_schema().defaults().values().clone();
    let texture = root
        .get_mut("texture")
        .and_then(acacia_asset::ImporterSettingValue::as_table_mut)
        .expect("texture settings table");
    texture.insert(
        "max_size".to_string(),
        acacia_asset::ImporterSettingValue::Integer(i64::from(target.max_texture_size())),
    );
    let compression = match target_texture_format(target) {
        TextureFormatOverride::Original => "none",
        TextureFormatOverride::Bc => "bc7",
        TextureFormatOverride::Astc => "astc4x4",
        TextureFormatOverride::Etc2 => "etc2",
    };
    texture.insert(
        "compression".to_string(),
        acacia_asset::ImporterSettingValue::String(compression.to_string()),
    );
    texture.insert(
        "color_space".to_string(),
        acacia_asset::ImporterSettingValue::String(
            match space {
                InputColorSpace::Srgb => "srgb",
                InputColorSpace::Linear => "linear",
            }
            .to_string(),
        ),
    );
    let settings = acacia_asset::ImporterSettings::new(root).expect("valid image settings");
    let ctx = crate::test_support::execute_request_for(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        source_dir.to_string_lossy().to_string(),
        settings,
        target.clone(),
    );
    let result = importer.execute(&ctx, &mut ()).expect("standalone import");
    let bytes = fs::read(&result.outputs[0].output_path).expect("read standalone ATEX");

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
    bytes
}

fn encode(png: &[u8], target: &ImportTarget, color_space: ColorSpace) -> EncodedTexture {
    AtexTextureEncoder::from_target(target)
        .encode(TextureEncodeRequest {
            preserve_channels: false,
            bytes: png,
            color_space,
            suggested_name: Some("albedo.png"),
        })
        .expect("embedded encode")
}

#[test]
fn embedded_srgb_matches_standalone_image_import() {
    let target = ImportTarget::standard("macos", acacia_asset::ImportRole::Client).unwrap();
    let png = varied_png(8, 8);

    let embedded = encode(&png, &target, ColorSpace::Srgb);
    assert_eq!(embedded.extension, "acaciadata");

    // Byte-identical to a loose image import of the same pixels: both paths
    // funnel through the shared `bake_atex_texture`.
    let standalone = standalone_atex(&png, &target, InputColorSpace::Srgb);
    assert_eq!(embedded.bytes, standalone);

    // The bytes are a valid ATEX container the runtime image loader reads,
    // compressed to the target's codec.
    let mut load_ctx = LoadContext::new(AssetId::new());
    load_ctx.extension = Some("acaciadata".to_string());
    let image = ImageLoader
        .load(&embedded.bytes, &mut load_ctx)
        .expect("embedded texture loads as ATEX");
    assert_eq!(image.format, ImageFormat::Bc7);
    assert!(image.is_data_complete());
}

#[test]
fn embedded_linear_matches_standalone_and_differs_from_srgb() {
    let target = ImportTarget::standard("macos", acacia_asset::ImportRole::Client).unwrap();
    let png = varied_png(8, 8);

    let linear = encode(&png, &target, ColorSpace::Linear);
    let srgb = encode(&png, &target, ColorSpace::Srgb);

    // A linear-hinted slot (normal / metallic-roughness / occlusion) is
    // baked as linear data and matches a standalone linear import.
    let standalone_linear = standalone_atex(&png, &target, InputColorSpace::Linear);
    assert_eq!(linear.bytes, standalone_linear);

    // The color-space hint actually changes the output: the linear path
    // skips the sRGB linearise round-trip and tags the compressor
    // differently, so the two containers are not identical.
    assert_ne!(linear.bytes, srgb.bytes);
}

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
            color_space: ColorSpace::Srgb,
            suggested_name: None,
        })
        .unwrap();
    let mut ctx = LoadContext::new(AssetId::new());
    ctx.extension = Some("acaciadata".to_string());
    let texture = ImageLoader.load(&encoded.bytes, &mut ctx).unwrap();
    assert_eq!(texture.format, ImageFormat::Rgba8);
    assert_eq!(texture.data, [211, 127, 63, 37]);
}
