use super::*;
use acacia_asset::{ImporterSettingValue, ImporterSettings};
use acacia_core::AssetId;
use acacia_loader::{AssetLoader, LoadContext};
use image::RgbaImage;
use std::fs;
use std::path::PathBuf;

fn make_temp_dir() -> PathBuf {
    let id = AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-img-test-{}", id));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn settings(
    asset_kind: &str,
    max_size: i64,
    compression: &str,
    generate_mips: bool,
) -> ImporterSettings {
    let defaults = crate::image_import_settings::image_import_settings_schema().defaults();
    let mut root = defaults.values().clone();
    root.insert(
        "asset_kind".to_string(),
        ImporterSettingValue::String(asset_kind.to_string()),
    );
    let texture = root
        .get_mut("texture")
        .and_then(ImporterSettingValue::as_table_mut)
        .expect("texture settings table");
    texture.insert(
        "max_size".to_string(),
        ImporterSettingValue::Integer(max_size),
    );
    texture.insert(
        "compression".to_string(),
        ImporterSettingValue::String(compression.to_string()),
    );
    texture.insert(
        "generate_mips".to_string(),
        ImporterSettingValue::Boolean(generate_mips),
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
    let importer = ImageImporter;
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
    assert!(!ImageImporter
        .metadata()
        .extensions
        .iter()
        .any(|extension| extension == "gif"));
}

#[test]
fn importer_reports_binary_algorithm_version() {
    let importer = ImageImporter;
    assert_eq!(
        importer.metadata().algorithm_version,
        IMAGE_IMPORTER_ALGORITHM
    );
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
        [(source_key, asset_id)].into_iter().collect(),
    )
    .unwrap();
    let analysis = ImageImporter.analyze(&request).expect("analyze image");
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
    let ctx = crate::test_support::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        default_settings(),
    );

    let result = ImageImporter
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
    let ctx = crate::test_support::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        default_settings(),
    );

    let result = ImageImporter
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
    let ctx = crate::test_support::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        default_settings(),
    );

    let result = ImageImporter
        .execute(&ctx, &mut ())
        .expect("import should succeed");

    let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
    assert_eq!(&cached[..4], b"ATEX");
    let mip_count = u32::from_le_bytes(cached[20..24].try_into().expect("mip_count slice"));
    assert_eq!(
        mip_count, 2,
        "2x2 image should produce 2 mip levels (2x2 and 1x1)"
    );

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
    let ctx = crate::test_support::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings("texture", 4_096, "auto", false),
    );

    let result = ImageImporter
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
    let ctx = crate::test_support::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        default_settings(),
    );

    let result = ImageImporter
        .execute(&ctx, &mut ())
        .expect("import should succeed");
    let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
    let loader = acacia_image::ImageLoader;
    let mut load_ctx = LoadContext::new(asset_id);
    load_ctx.extension = Some("acaciadata".to_string());
    let image = loader
        .load(&cached, &mut load_ctx)
        .expect("runtime loader should decode imported texture");

    assert_eq!(image.width, 2);
    assert_eq!(image.height, 2);
    assert_eq!(image.format, acacia_image::ImageFormat::Rgba8);
    assert_eq!(image.mip_count(), 2);
    assert!(image.is_data_complete());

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
    let ctx = crate::test_support::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings("texture", 2, "auto", true),
    );

    let result = ImageImporter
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
    let ctx = crate::test_support::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings("texture", 4_096, "bc7", true),
    );

    let result = ImageImporter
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
    assert_eq!(image.format, acacia_image::ImageFormat::Bc7);
    assert!(image.is_data_complete());

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
