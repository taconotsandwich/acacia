use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata, TextureFormatOverride,
};
use acacia_import_support::compression::{
    bake_atex_texture, resolve_texture_format, InputColorSpace,
};
#[cfg(feature = "acacia-render2d")]
use acacia_import_support::sprite_emit::{
    emit_sprite_outputs, map_color_space, map_filter, map_wrap, StoredSpriteCommon,
};
use acacia_import_support::sprite_settings::{sidecar_path, SpriteImportSettings};
#[cfg(feature = "acacia-render2d")]
use acacia_import_support::sprite_slicing::slice_sprites;

/// Importer for common image formats.
///
/// Decodes source images, clamps to `max_texture_size`, generates a full mip
/// chain in linear colour space, optionally premultiplies alpha so the
/// renderer avoids edge halos, then optionally compresses to a GPU format
/// (BC7/ASTC/ETC2). The output is sRGB-tagged for diffuse content so the
/// GPU sampler can linearise at draw time.
pub struct ImageImporter {
    pub max_texture_size: u32,
    pub texture_format: TextureFormatOverride,
    /// When `true`, premultiply alpha before mip generation. Default `true`
    /// matches the renderer's `ONE, ONE_MINUS_SRC_ALPHA` blend setup.
    pub premultiply: bool,
    /// Input colour space. sRGB inputs are linearised before resampling and
    /// re-encoded as sRGB for the output mips.
    pub input_color_space: InputColorSpace,
}

impl Default for ImageImporter {
    fn default() -> Self {
        Self {
            max_texture_size: 4096,
            texture_format: TextureFormatOverride::Original,
            premultiply: true,
            input_color_space: InputColorSpace::Srgb,
        }
    }
}

/// Importer fingerprint for the binary stored-sprite and atlas payloads.
pub const IMAGE_IMPORTER_FINGERPRINT: &str = "binary-value";

impl Importer for ImageImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "image",
            IMAGE_IMPORTER_FINGERPRINT,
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
        let source = Path::new(request.source_path());
        let mut fingerprint_inputs = Vec::new();
        let mut claimed_sources = Vec::new();
        if let Some(sidecar) = sidecar_path(source) {
            fingerprint_inputs.push(sidecar.clone());
            claimed_sources.push(sidecar);
        }
        #[cfg(feature = "acacia-terrain")]
        {
            let terrain_sidecar = crate::terrain_settings::sidecar_path(source);
            fingerprint_inputs.extend(crate::terrain_data_importer::terrain_fingerprint_inputs(
                source,
            ));
            if let Some(sidecar) = terrain_sidecar {
                claimed_sources.push(sidecar);
            }
        }
        let mut analysis = ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_fingerprint_inputs(fingerprint_inputs)?
            .with_claimed_sources(claimed_sources)?;
        #[cfg(feature = "acacia-render2d")]
        if let Some(settings) = SpriteImportSettings::load_for_source(source)? {
            let resolved = settings.resolve_for_profile(request.target().platform());
            if let Some(reference) = resolved.texture.sibling_normal {
                analysis = analysis.with_resolved_asset_references(request, [reference])?;
            }
        }
        Ok(analysis)
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        // The importer registry maps each extension to exactly one importer,
        // so `TerrainTileImporter` cannot claim `png`/`tiff`/... without
        // hijacking every ordinary image import. Instead, a source image
        // that carries a `.terrainimport` sidecar declaring
        // `role = "heightmap"` is rerouted here, before the texture
        // pipeline runs; everything else falls through unchanged.
        #[cfg(feature = "acacia-terrain")]
        if let Some(result) = crate::terrain_data_importer::try_import_terrain_source_image(ctx)? {
            return Ok(result);
        }

        // Parse the sidecar (if any). Resolved settings layer
        // defaults -> top-level -> `[platform.<active>]`.
        let sidecar = SpriteImportSettings::load_for_source(Path::new(ctx.source_path()))?;
        let resolved = sidecar
            .as_ref()
            .map(|s| s.resolve_for_profile(ctx.target().platform()));

        // Profile-driven overrides win over importer-default settings. The
        // pipeline threads the exact target through `ctx.target`.
        // Sidecar `[texture]` max_size further narrows the cap, if specified.
        let mut max_size = ctx
            .target()
            .max_texture_size()
            .min(self.max_texture_size);
        if let Some(resolved) = resolved.as_ref() {
            if let Some(sidecar_cap) = resolved.texture.max_size {
                max_size = max_size.min(sidecar_cap);
            }
        }
        let texture_format = resolve_texture_format(
            self.texture_format,
            ctx.target().texture_format(),
            resolved.as_ref().and_then(|r| r.texture.compression),
        );
        // Effective sidecar color-space: explicit setting wins. If the image
        // is tagged as a normal map (`normal_map = true`) without an explicit
        // color-space, fall back to Linear — normal-vector data must not be
        // gamma-encoded.
        let sidecar_color_space = resolved.as_ref().and_then(|r| {
            r.texture
                .color_space
                .or(matches!(r.texture.normal_map, Some(true))
                    .then_some(acacia_import_support::sprite_settings::SidecarColorSpace::Linear))
        });
        let input_color_space = sidecar_color_space
            .map(|cs| match cs {
                acacia_import_support::sprite_settings::SidecarColorSpace::Linear => {
                    InputColorSpace::Linear
                }
                acacia_import_support::sprite_settings::SidecarColorSpace::Srgb => {
                    InputColorSpace::Srgb
                }
            })
            .unwrap_or(self.input_color_space);
        let premultiply = resolved
            .as_ref()
            .and_then(|r| r.texture.premultiply)
            .unwrap_or(self.premultiply);

        let bytes = fs::read(ctx.source_path())?;
        let dynamic = image::load_from_memory(&bytes)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
        let rgba = dynamic.to_rgba8();
        let (src_w, src_h) = rgba.dimensions();

        // Clamp, mip, premultiply, compress, and serialize the ATEX container
        // through the shared baking path, so a standalone image import and a
        // model's embedded texture produce byte-identical output.
        let baked = bake_atex_texture(
            rgba.into_raw(),
            src_w,
            src_h,
            max_size,
            texture_format,
            premultiply,
            input_color_space,
        )
        .map_err(AssetRegistryError::Import)?;
        #[cfg(feature = "acacia-render2d")]
        let (w, h) = (baked.width, baked.height);

        // Resolve the exact-target cache file. Target keying lives in
        // `ImportExecuteRequest::output_path`. We override the `.bin` extension with
        // `.tex` to match the ATEX format convention.
        let cache_bin = ctx.output_path(ctx.asset_id());
        let cache_bin_path = Path::new(&cache_bin);
        let cache_parent = cache_bin_path
            .parent()
            .ok_or_else(|| AssetRegistryError::Import("cache path has no parent".to_string()))?;
        let output_path = cache_parent.join(format!("{}.tex", ctx.asset_id()));
        fs::create_dir_all(cache_parent)?;

        fs::write(&output_path, &baked.atex)?;
        let dependencies = ctx.dependencies().to_vec();
        let primary = acacia_asset::ImportOutput {
            asset_id: ctx.asset_id(),
            subasset: None,
            type_name: "Texture".to_string(),
            output_path: output_path.to_string_lossy().to_string(),
            dependencies: dependencies.clone(),
        };

        // Without a sidecar, emit the texture as the sole import output.
        let Some(resolved_settings) = resolved else {
            return Ok(ImportResult {
                outputs: vec![primary],
            });
        };
        #[cfg(not(feature = "acacia-render2d"))]
        {
            let _ = resolved_settings;
            return Ok(ImportResult {
                outputs: vec![primary],
            });
        }

        #[cfg(feature = "acacia-render2d")]
        {
            // Sidecar present: slice the *decoded* RGBA so per-pixel modes
            // (automatic) operate on the same bytes the GPU eventually sees.
            // `baked.rgba` is post-downscale but pre-premultiply, so alpha
            // thresholds match what the artist sees.
            let emissions = slice_sprites(w, h, &baked.rgba, &resolved_settings)
                .map_err(AssetRegistryError::Import)?;
            // Resolve the companion normal-map reference (if any) into an
            // AssetId so every emitted StoredSprite carries it. The path is
            // resolved through the same project-relative pipeline used by
            // `AnimationClip2D` `.acaciadata` frame refs.
            let normal_map = match resolved_settings.texture.sibling_normal.as_deref() {
                Some(reference) => {
                    let id = ctx.resolve_asset_reference(reference).ok_or_else(|| {
                        AssetRegistryError::Import(format!(
                            "sprite '{}' sibling_normal '{}' did not resolve",
                            ctx.source_path(),
                            reference
                        ))
                    })?;
                    Some(id)
                }
                None => None,
            };
            let common = StoredSpriteCommon {
                pixels_per_unit: resolved_settings
                    .sprite
                    .pixels_per_unit
                    .unwrap_or(acacia_render2d::sprite_asset::DEFAULT_PIXELS_PER_UNIT),
                color_space: map_color_space(sidecar_color_space),
                premultiplied: premultiply,
                filter: map_filter(resolved_settings.texture.filter),
                wrap: map_wrap(resolved_settings.texture.wrap),
                normal_map,
            };
            let mut subasset_outputs = emit_sprite_outputs(
                ctx,
                ctx.asset_id(),
                "atlas.atlas",
                w,
                h,
                &emissions,
                &common,
            )?;

            let mut outputs = Vec::with_capacity(1 + subasset_outputs.len());
            outputs.push(primary);
            outputs.append(&mut subasset_outputs);

            Ok(ImportResult { outputs })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            IMAGE_IMPORTER_FINGERPRINT
        );
    }

    #[test]
    fn analysis_claims_sprite_sidecar() {
        let source = Path::new("/project/assets/hero.png");
        let sidecar = Path::new("/project/assets/hero.png.spriteimport").to_path_buf();
        let analysis = ImageImporter::default()
            .analyze(&crate::test_support::analyze_request(
                source.to_string_lossy(),
                "/project/assets",
            ))
            .expect("analyze image");
        assert!(analysis.fingerprint_inputs().contains(&sidecar));
        assert!(analysis.claimed_sources().contains(&sidecar));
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
            acacia_asset::ImporterSettings::empty(),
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
            acacia_asset::ImporterSettings::empty(),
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
            acacia_asset::ImporterSettings::empty(),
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
            acacia_asset::ImporterSettings::empty(),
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
            acacia_asset::ImporterSettings::empty(),
        );

        let importer = ImageImporter {
            max_texture_size: 2,
            texture_format: TextureFormatOverride::Original,
            premultiply: true,
            input_color_space: InputColorSpace::Srgb,
        };
        let result = importer.execute(&ctx).expect("import should succeed");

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
            acacia_asset::ImporterSettings::empty(),
        );

        let importer = ImageImporter {
            max_texture_size: 4096,
            texture_format: TextureFormatOverride::Bc,
            premultiply: true,
            input_color_space: InputColorSpace::Srgb,
        };
        let result = importer.execute(&ctx).expect("import should succeed");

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
