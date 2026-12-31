use super::*;
use acacia_asset::ImporterSettings;
use acacia_core::AssetId;
use acacia_loader::{AssetLoader, LoadContext};
use image::RgbaImage;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn make_temp_dir() -> PathBuf {
    let id = AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-img-test-{}", id));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn settings(asset_kind: &str, max_size: i64, compression: &str, generate_mips: bool) -> ImporterSettings {
    let defaults = crate::image_import_settings::image_import_settings_schema().defaults();
    let mut root = defaults.values().clone();
    root.insert(
        "asset_kind".to_string(),
        acacia_binary::Value::String(asset_kind.to_string()),
    );
    let texture = root
        .get_mut("texture")
        .and_then(acacia_binary::Value::as_table_mut)
        .expect("texture settings table");
    texture.insert("max_size".to_string(), acacia_binary::Value::Integer(max_size));
    texture.insert(
        "compression".to_string(),
        acacia_binary::Value::String(compression.to_string()),
    );
    texture.insert(
        "generate_mips".to_string(),
        acacia_binary::Value::Boolean(generate_mips),
    );
    ImporterSettings::new(root).expect("valid image settings")
}

fn default_settings() -> ImporterSettings {
    crate::image_import_settings::image_import_settings_schema().defaults()
}

fn minimal_png_rgba(r: u8, g: u8, b: u8, a: u8) -> Vec<u8> {
    let mut buf = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut buf);
    use image::ImageEncoder;
    encoder
        .write_image(&[r, g, b, a], 1, 1, image::ExtendedColorType::Rgba8)
        .expect("encode png");
    buf
}

fn make_png(width: u32, height: u32) -> Vec<u8> {
    let pixels: Vec<u8> = (0..width * height)
        .flat_map(|i| {
            let v = (i % 256) as u8;
            [v, v, v, 255]
        })
        .collect();
    let mut buf = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut buf);
    use image::ImageEncoder;
    encoder
        .write_image(&pixels, width, height, image::ExtendedColorType::Rgba8)
        .expect("encode png");
    buf
}

#[test]
fn extensions_include_the_owned_image_formats() {
    let importer = ImageImporter::default();
    let exts = importer.metadata().extensions;
    assert!(exts.iter().any(|extension| extension == "png"));
    assert!(exts.iter().any(|extension| extension == "jpg"));
    assert!(exts.iter().any(|extension| extension == "jpeg"));
    assert!(exts.iter().any(|extension| extension == "tga"));
    assert!(exts.iter().any(|extension| extension == "bmp"));
    assert!(exts.iter().any(|extension| extension == "hdr"));
    assert!(exts.iter().any(|extension| extension == "webp"));
    assert!(exts.iter().any(|extension| extension == "tiff"));
}

#[test]
fn animated_gif_sources_are_not_owned_by_the_image_importer() {
    assert!(
        !ImageImporter::default()
            .metadata()
            .extensions
            .iter()
            .any(|extension| extension == "gif")
    );
}

#[test]
fn importer_reports_binary_algorithm_version() {
    let importer = ImageImporter::default();
    assert_eq!(importer.metadata().algorithm_version, IMAGE_IMPORTER_ALGORITHM);
}

#[test]
fn analysis_accepts_complete_texture_settings() {
    let source_key = acacia_asset::AssetKey::project("assets/hero.png").unwrap();
    let asset_id = source_key.deterministic_id();
    let request = ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        "/project/assets/hero.png",
        "/project/assets",
        settings("texture", 2_048, "none", false),
        acacia_asset::ImportTarget::default(),
        BTreeMap::from([(source_key, asset_id)]),
    )
    .unwrap();
    let analysis = ImageImporter::default().analyze(&request).expect("analyze image");
    assert_eq!(analysis.action_variant(), IMAGE_IMPORTER_ALGORITHM);
}

#[test]
fn import_copies_png_to_cache() {
    let source_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_file = source_dir.join("texture.png");
    let png_data = minimal_png_rgba(255, 0, 0, 255);
    fs::write(&source_file, &png_data).expect("write source");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        default_settings(),
    );

    let result = ImageImporter::default()
        .execute(&ctx, &mut ())
        .expect("import should succeed");

    let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
    assert_eq!(&cached[..4], b"ATEX");
    assert!(Path::new(&result.outputs[0].output_path).is_file());
    assert!(result.outputs[0].output_path.ends_with(".acaciadata"));

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_copies_jpg_to_cache() {
    let source_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_file = source_dir.join("photo.jpg");
    let img = RgbaImage::from_pixel(1, 1, image::Rgba([0, 128, 255, 255]));
    let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
    let mut jpg_data = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg_data, 90);
    use image::ImageEncoder;
    encoder
        .write_image(rgb.as_raw(), 1, 1, image::ExtendedColorType::Rgb8)
        .expect("encode jpg");
    fs::write(&source_file, &jpg_data).expect("write source");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        default_settings(),
    );

    let result = ImageImporter::default()
        .execute(&ctx, &mut ())
        .expect("import should succeed");

    let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
    assert_eq!(&cached[..4], b"ATEX");
    assert!(result.outputs[0].output_path.ends_with(".acaciadata"));

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_generates_mip_chain() {
    let source_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_file = source_dir.join("mips.png");
    let png_data = make_png(2, 2);
    fs::write(&source_file, &png_data).expect("write source");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        default_settings(),
    );

    let result = ImageImporter::default()
        .execute(&ctx, &mut ())
        .expect("import should succeed");

    let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
    assert_eq!(&cached[..4], b"ATEX");
    let mip_count = u32::from_le_bytes(cached[20..24].try_into().expect("mip_count slice"));
    assert_eq!(mip_count, 2, "2x2 image should produce 2 mip levels (2x2 and 1x1)");

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_respects_disabled_mip_generation() {
    let source_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_file = source_dir.join("no-mips.png");
    fs::write(&source_file, make_png(2, 2)).expect("write source");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings("texture", 4_096, "auto", false),
    );

    let result = ImageImporter::default()
        .execute(&ctx, &mut ())
        .expect("import should succeed");

    let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
    let mip_count = u32::from_le_bytes(cached[20..24].try_into().expect("mip_count slice"));
    assert_eq!(mip_count, 1);

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn imported_texture_loads_as_runtime_image() {
    let source_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_file = source_dir.join("runtime.png");
    let png_data = make_png(2, 2);
    fs::write(&source_file, &png_data).expect("write source");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        default_settings(),
    );

    let result = ImageImporter::default()
        .execute(&ctx, &mut ())
        .expect("import should succeed");
    let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
    let loader = acacia_image::ImageLoader;
    let mut load_ctx = LoadContext::new(asset_id);
    load_ctx.extension = Some("acaciadata".to_string());
    let image = loader
        .load(&cached, &mut load_ctx)
        .expect("runtime loader should decode imported texture");

    assert_eq!(image.width(), 2);
    assert_eq!(image.height(), 2);
    assert_eq!(
        acacia_image::engine::texture_format(&image),
        acacia_image::ImageFormat::Rgba8
    );
    assert_eq!(image.mip_level_count(), 2);
    assert!(acacia_image::engine::texture_is_data_complete(&image));

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_downscales_oversized_image() {
    let source_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_file = source_dir.join("big.png");
    let png_data = make_png(4, 4);
    fs::write(&source_file, &png_data).expect("write source");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings("texture", 2, "auto", true),
    );

    let result = ImageImporter::default()
        .execute(&ctx, &mut ())
        .expect("import should succeed");

    let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
    let width = u32::from_le_bytes(cached[8..12].try_into().expect("width slice"));
    let height = u32::from_le_bytes(cached[12..16].try_into().expect("height slice"));
    assert_eq!(width, 2);
    assert_eq!(height, 2);

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_writes_compressed_pixel_format() {
    let source_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_file = source_dir.join("compressed.png");
    let png_data = make_png(4, 4);
    fs::write(&source_file, &png_data).expect("write source");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings("texture", 4_096, "bc7", true),
    );

    let result = ImageImporter::default()
        .execute(&ctx, &mut ())
        .expect("import should succeed");

    let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
    let pixel_format = u32::from_le_bytes(cached[16..20].try_into().expect("pixel_format slice"));
    assert_eq!(pixel_format, acacia_import_support::compression::FORMAT_BC7);

    let loader = acacia_image::ImageLoader;
    let mut load_ctx = LoadContext::new(asset_id);
    load_ctx.extension = Some("acaciadata".to_string());
    let image = loader
        .load(&cached, &mut load_ctx)
        .expect("runtime loader should decode compressed texture");
    assert_eq!(
        acacia_image::engine::texture_format(&image),
        acacia_image::ImageFormat::Bc7
    );
    assert!(acacia_image::engine::texture_is_data_complete(&image));

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

fn encode_png(pixels: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut buf = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut buf);
    use image::ImageEncoder;
    encoder
        .write_image(pixels, width, height, image::ExtendedColorType::Rgba8)
        .expect("encode png");
    buf
}

/// Distinct translucent pixels, so any change to colour or alpha shows.
fn translucent_pixels(width: u32, height: u32) -> Vec<u8> {
    (0..width * height)
        .flat_map(|i| {
            [
                (i * 37 % 256) as u8,
                (i * 101 % 256) as u8,
                (255 - i * 13 % 256) as u8,
                (i * 59 % 256) as u8,
            ]
        })
        .collect()
}

/// Import `pixels` as a texture with default settings under `target` and load
/// the result the way the runtime does.
fn import_texture_pixels(
    pixels: &[u8],
    width: u32,
    height: u32,
    target: acacia_asset::ImportTarget,
) -> acacia_image::Texture {
    import_source("icon.png", &encode_png(pixels, width, height), target)
}

/// Import the encoded image `bytes`, written as the source file `file_name`,
/// as a texture with default settings under `target` and load the result the
/// way the runtime does.
fn import_source(file_name: &str, bytes: &[u8], target: acacia_asset::ImportTarget) -> acacia_image::Texture {
    let source_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let source_file = source_dir.join(file_name);
    fs::write(&source_file, bytes).expect("write source");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request_for(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        source_dir.to_string_lossy().to_string(),
        default_settings(),
        target,
    );
    let result = ImageImporter::default()
        .execute(&ctx, &mut ())
        .expect("import should succeed");
    let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
    let mut load_ctx = LoadContext::new(asset_id);
    load_ctx.extension = Some("acaciadata".to_string());
    let texture = acacia_image::ImageLoader
        .load(&cached, &mut load_ctx)
        .expect("runtime loader should decode imported texture");

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
    texture
}

fn linux_client() -> acacia_asset::ImportTarget {
    acacia_asset::ImportTarget::standard("linux", acacia_asset::ImportRole::Client).expect("linux client target")
}

/// The extent rule a GPU texture upload enforces (`acacia-rhi` texture
/// validation): whole blocks of the stored format.
fn uploads(texture: &acacia_image::Texture) -> bool {
    let (block_width, block_height) = acacia_image::engine::texture_format(texture).block_dimensions();
    texture.width().is_multiple_of(block_width)
        && texture.height().is_multiple_of(block_height)
        && acacia_image::engine::texture_is_data_complete(texture)
}

#[test]
fn an_original_format_texture_keeps_its_source_pixels_and_alpha() {
    let pixels = vec![
        255, 255, 255, 192, 255, 255, 255, 95, 200, 100, 50, 128, 0, 0, 0, 0, //
        10, 200, 30, 255, 255, 255, 255, 247, 255, 255, 255, 0, 37, 180, 220, 1,
    ];
    let target = acacia_asset::ImportTarget::default();
    assert_eq!(target.texture_format(), acacia_asset::TextureFormatOverride::Original);

    let texture = import_texture_pixels(&pixels, 4, 2, target);

    assert_eq!(
        acacia_image::engine::texture_format(&texture),
        acacia_image::ImageFormat::Rgba8
    );
    assert_eq!((texture.width(), texture.height()), (4, 2));
    assert_eq!(acacia_image::engine::texture_data(&texture), pixels);
}

#[test]
fn webp_tiff_and_tga_sources_import_with_their_exact_pixels() {
    // No pixel is fully transparent, so a lossless encoder has no hidden
    // colour it may drop.
    let pixels: Vec<u8> = translucent_pixels(4, 2)
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[red, green, blue, alpha]| [red, green, blue, alpha.max(1)])
        .collect();
    for (file_name, format) in [
        ("icon.webp", image::ImageFormat::WebP),
        ("icon.tif", image::ImageFormat::Tiff),
        ("icon.tiff", image::ImageFormat::Tiff),
        ("icon.tga", image::ImageFormat::Tga),
    ] {
        let mut encoded = std::io::Cursor::new(Vec::new());
        RgbaImage::from_raw(4, 2, pixels.clone())
            .expect("the pixels fill the image")
            .write_to(&mut encoded, format)
            .expect("the image encodes");

        let texture = import_source(file_name, &encoded.into_inner(), acacia_asset::ImportTarget::default());

        assert_eq!(
            acacia_image::engine::texture_format(&texture),
            acacia_image::ImageFormat::Rgba8,
            "{file_name}"
        );
        assert_eq!((texture.width(), texture.height()), (4, 2), "{file_name}");
        assert_eq!(acacia_image::engine::texture_data(&texture), pixels, "{file_name}");
    }
}

#[test]
fn a_png_named_tga_imports_by_its_signature() {
    let pixels = translucent_pixels(4, 2);

    let texture = import_source(
        "icon.tga",
        &encode_png(&pixels, 4, 2),
        acacia_asset::ImportTarget::default(),
    );

    assert_eq!(acacia_image::engine::texture_data(&texture), pixels);
}

#[test]
fn a_texture_off_the_block_grid_imports_and_uploads_under_a_block_format() {
    let pixels = translucent_pixels(13, 10);
    let target = linux_client();
    assert_eq!(target.texture_format(), acacia_asset::TextureFormatOverride::Bc);

    let texture = import_texture_pixels(&pixels, 13, 10, target);

    assert_eq!((texture.width(), texture.height()), (13, 10));
    assert!(
        uploads(&texture),
        "{:?} 13x10 must upload",
        acacia_image::engine::texture_format(&texture)
    );
    assert_eq!(
        acacia_image::engine::texture_format(&texture),
        acacia_image::ImageFormat::Rgba8
    );
    assert_eq!(acacia_image::engine::texture_data(&texture), pixels);
}

#[test]
fn a_block_format_profile_still_bakes_whole_block_textures_to_bc7() {
    let texture = import_texture_pixels(&translucent_pixels(16, 12), 16, 12, linux_client());

    assert_eq!(
        acacia_image::engine::texture_format(&texture),
        acacia_image::ImageFormat::Bc7
    );
    assert_eq!((texture.width(), texture.height()), (16, 12));
    assert!(uploads(&texture));
}

#[cfg(feature = "model-textures")]
mod atex_parity;
