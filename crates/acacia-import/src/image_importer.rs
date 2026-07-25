use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata,
};
use acacia_import_support::compression::{
    bake_atex_texture, resolve_texture_format, InputColorSpace,
};
#[cfg(feature = "acacia-render2d")]
use acacia_import_support::sprite_emit::{
    emit_sprite_outputs, map_color_space, map_filter, map_wrap, StoredSpriteCommon,
};
use acacia_import_support::sprite_settings::TextureColorSpace;
#[cfg(feature = "acacia-render2d")]
use acacia_import_support::sprite_slicing::slice_sprites;

use crate::image_import_settings::{
    decode_image_import_settings, ImageAssetKind, ImageImportSettings,
};

#[derive(Default)]
pub struct ImageImporter;

/// Importer algorithm identity for the binary stored-sprite and atlas payloads.
pub const IMAGE_IMPORTER_ALGORITHM: &str = "binary-value";

impl Importer for ImageImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "image",
            IMAGE_IMPORTER_ALGORITHM,
            "acacia-render",
            [
                "png", "jpg", "jpeg", "tga", "bmp", "hdr", "exr", "webp", "gif", "tif", "tiff",
            ],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        crate::image_import_settings::image_import_settings_schema()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let settings = decode_image_import_settings(request.settings())?;
        let mut analysis = ImportAnalysis::new(self.metadata().algorithm_version)?;
        match settings.asset_kind {
            ImageAssetKind::Texture => Ok(analysis),
            ImageAssetKind::Sprite => {
                #[cfg(feature = "acacia-render2d")]
                if !settings.texture.sibling_normal.is_empty() {
                    analysis = analysis.with_resolved_asset_references(
                        request,
                        [settings.texture.sibling_normal],
                    )?;
                }
                Ok(analysis)
            }
            ImageAssetKind::Terrain => {
                #[cfg(feature = "acacia-terrain")]
                {
                    let inputs = crate::terrain_data_importer::terrain_input_paths(
                        Path::new(request.source_path()),
                        &settings.terrain,
                    );
                    Ok(analysis.with_source_inputs(inputs)?)
                }
                #[cfg(not(feature = "acacia-terrain"))]
                {
                    Err(AssetRegistryError::Import(
                        "image asset_kind 'terrain' requires package acacia-terrain".to_string(),
                    ))
                }
            }
        }
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let settings = decode_image_import_settings(ctx.settings())?;
        match settings.asset_kind {
            ImageAssetKind::Terrain => {
                #[cfg(feature = "acacia-terrain")]
                {
                    return crate::terrain_data_importer::import_terrain_source_image(
                        ctx,
                        &settings.terrain,
                    );
                }
                #[cfg(not(feature = "acacia-terrain"))]
                {
                    return Err(AssetRegistryError::Import(
                        "image asset_kind 'terrain' requires package acacia-terrain".to_string(),
                    ));
                }
            }
            ImageAssetKind::Texture | ImageAssetKind::Sprite => {}
        }
        import_texture_or_sprite(ctx, &settings)
    }
}

fn import_texture_or_sprite(
    ctx: &ImportExecuteRequest,
    settings: &ImageImportSettings,
) -> Result<ImportResult, AssetRegistryError> {
    let max_size = ctx
        .target()
        .max_texture_size()
        .min(settings.texture.max_size);
    let texture_format =
        resolve_texture_format(ctx.target().texture_format(), settings.texture.compression);
    let input_color_space = match settings.texture.color_space {
        TextureColorSpace::Srgb => InputColorSpace::Srgb,
        TextureColorSpace::Linear => InputColorSpace::Linear,
    };

    let bytes = fs::read(ctx.source_path())?;
    let dynamic = image::load_from_memory(&bytes)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string()))?;
    let rgba = dynamic.to_rgba8();
    let (source_width, source_height) = rgba.dimensions();
    let baked = bake_atex_texture(
        rgba.into_raw(),
        source_width,
        source_height,
        max_size,
        settings.texture.generate_mips,
        texture_format,
        settings.texture.premultiply,
        input_color_space,
    )
    .map_err(AssetRegistryError::Import)?;
    #[cfg(feature = "acacia-render2d")]
    let (width, height) = (baked.width, baked.height);

    let cache_bin = ctx.output_path(ctx.asset_id());
    let cache_bin_path = Path::new(&cache_bin);
    let cache_parent = cache_bin_path
        .parent()
        .ok_or_else(|| AssetRegistryError::Import("cache path has no parent".to_string()))?;
    let output_path = cache_parent.join(format!("{}.tex", ctx.asset_id()));
    fs::create_dir_all(cache_parent)?;

    fs::write(&output_path, &baked.atex)?;
    let dependencies: Vec<acacia_core::AssetId> = ctx
        .asset_dependencies()
        .iter()
        .map(acacia_asset::ImportAssetDependency::asset_id)
        .collect();
    let primary = acacia_asset::ImportOutput {
        asset_id: ctx.asset_id(),
        subasset: None,
        type_name: "Texture".to_string(),
        output_path: output_path.to_string_lossy().to_string(),
        dependencies: dependencies.clone(),
    };

    if matches!(settings.asset_kind, ImageAssetKind::Texture) {
        return Ok(ImportResult {
            outputs: vec![primary],
        });
    }

    #[cfg(not(feature = "acacia-render2d"))]
    {
        Err(AssetRegistryError::Import(
            "image asset_kind 'sprite' requires package acacia-render2d".to_string(),
        ))
    }

    #[cfg(feature = "acacia-render2d")]
    {
        let emissions = slice_sprites(width, height, &baked.rgba, &settings.sprite)
            .map_err(AssetRegistryError::Import)?;
        let normal_map = if settings.texture.sibling_normal.is_empty() {
            None
        } else {
            let reference = &settings.texture.sibling_normal;
            let id = ctx.resolve_asset_reference(reference).ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "sprite '{}' sibling_normal '{}' did not resolve",
                    ctx.source_path(),
                    reference
                ))
            })?;
            Some(id)
        };
        let common = StoredSpriteCommon {
            pixels_per_unit: settings.sprite.pixels_per_unit,
            color_space: map_color_space(settings.texture.color_space),
            premultiplied: settings.texture.premultiply,
            filter: map_filter(settings.texture.filter),
            wrap: map_wrap(settings.texture.wrap),
            normal_map,
        };
        let mut subasset_outputs = emit_sprite_outputs(
            ctx,
            ctx.asset_id(),
            "atlas.atlas",
            width,
            height,
            &emissions,
            &common,
        )?;

        let mut outputs = Vec::with_capacity(1 + subasset_outputs.len());
        outputs.push(primary);
        outputs.append(&mut subasset_outputs);

        Ok(ImportResult { outputs })
    }
}

#[cfg(test)]
mod tests {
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
    fn extensions_include_all_image_formats() {
        let importer = ImageImporter::default();
        let exts = importer.metadata().extensions;
        assert!(exts.iter().any(|extension| extension == "png"));
        assert!(exts.iter().any(|extension| extension == "jpg"));
        assert!(exts.iter().any(|extension| extension == "jpeg"));
        assert!(exts.iter().any(|extension| extension == "tga"));
        assert!(exts.iter().any(|extension| extension == "bmp"));
        assert!(exts.iter().any(|extension| extension == "hdr"));
        assert!(exts.iter().any(|extension| extension == "webp"));
        assert!(exts.iter().any(|extension| extension == "gif"));
        assert!(exts.iter().any(|extension| extension == "tiff"));
    }

    #[test]
    fn importer_reports_binary_algorithm_version() {
        let importer = ImageImporter::default();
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
        let analysis = ImageImporter::default()
            .analyze(&request)
            .expect("analyze image");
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

        let result = ImageImporter::default()
            .execute(&ctx)
            .expect("import should succeed");

        let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
        assert_eq!(&cached[..4], b"ATEX");
        assert!(Path::new(&result.outputs[0].output_path).is_file());
        assert!(result.outputs[0].output_path.ends_with(".tex"));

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

        let result = ImageImporter::default()
            .execute(&ctx)
            .expect("import should succeed");

        let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
        assert_eq!(&cached[..4], b"ATEX");
        assert!(result.outputs[0].output_path.ends_with(".tex"));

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

        let result = ImageImporter::default()
            .execute(&ctx)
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

        let result = ImageImporter::default()
            .execute(&ctx)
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

        let result = ImageImporter::default()
            .execute(&ctx)
            .expect("import should succeed");
        let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
        let loader = acacia_image::ImageLoader;
        let mut load_ctx = LoadContext::new(asset_id);
        load_ctx.extension = Some("tex".to_string());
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

        let result = ImageImporter::default()
            .execute(&ctx)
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

        let result = ImageImporter::default()
            .execute(&ctx)
            .expect("import should succeed");

        let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
        let pixel_format =
            u32::from_le_bytes(cached[16..20].try_into().expect("pixel_format slice"));
        assert_eq!(pixel_format, acacia_import_support::compression::FORMAT_BC7);

        let loader = acacia_image::ImageLoader;
        let mut load_ctx = LoadContext::new(asset_id);
        load_ctx.extension = Some("tex".to_string());
        let image = loader
            .load(&cached, &mut load_ctx)
            .expect("runtime loader should decode compressed texture");
        assert_eq!(image.format, acacia_image::ImageFormat::Bc7);
        assert!(image.is_data_complete());

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }
}
