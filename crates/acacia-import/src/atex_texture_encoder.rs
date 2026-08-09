//! ATEX encoder for embedded model textures.
//!
//! FBX and glTF frontends surface embedded textures as raw PNG/JPEG bytes. The
//! format crates default to `PassthroughEncoder`, which writes those bytes
//! verbatim, so an embedded texture bypasses the ATEX compression a standalone
//! image file gets. The asset pipeline injects [`AtexTextureEncoder`] instead,
//! routing the same pixels through the shared texture baking
//! path so a model's embedded texture is byte-identical to the same image
//! imported as a loose file under the exact target.

use acacia_asset::{AssetRegistryError, ImportTarget, TextureFormatOverride};
use acacia_model_import::{ColorSpace, EncodedTexture, TextureEncodeRequest, TextureEncoder};

use acacia_import_support::compression::{
    bake_atex_texture, target_texture_format, AtexBakeOptions, InputColorSpace,
};

/// The sub-asset fragment extension a baked texture uses
/// (`texture/{i}.acaciadata`), matching standalone ATEX output.
const BAKED_TEXTURE_EXTENSION: &str = "acaciadata";

/// Encodes embedded model textures into ATEX containers, tuned to a platform
/// target so the output matches a standalone image import.
pub struct AtexTextureEncoder {
    max_size: u32,
    texture_format: TextureFormatOverride,
    premultiply: bool,
}

impl AtexTextureEncoder {
    /// Build an encoder whose size cap and codec match a standalone image
    /// import under `target`: the target's size cap and default codec, with
    /// premultiplied alpha (the image importer default).
    pub fn from_target(target: &ImportTarget) -> Self {
        Self {
            max_size: target.max_texture_size(),
            texture_format: target_texture_format(target),
            premultiply: true,
        }
    }
}

impl TextureEncoder for AtexTextureEncoder {
    fn encode(
        &self,
        request: TextureEncodeRequest<'_>,
    ) -> Result<EncodedTexture, AssetRegistryError> {
        let decoded = image::load_from_memory(request.bytes).map_err(|err| {
            AssetRegistryError::Import(format!("embedded texture decode error: {err}"))
        })?;
        let rgba = decoded.to_rgba8();
        let (width, height) = rgba.dimensions();
        // The color-space hint is set per material slot by the frontends
        // (base-color/emissive sRGB; normal/metallic-roughness/occlusion
        // linear). The IR's `ColorSpace` default is sRGB, which matches the
        // standalone image importer's default when a slot leaves it unset.
        let input_space = match request.color_space {
            ColorSpace::Srgb => InputColorSpace::Srgb,
            ColorSpace::Linear => InputColorSpace::Linear,
        };
        let baked = bake_atex_texture(
            rgba.into_raw(),
            width,
            height,
            AtexBakeOptions {
                max_size: self.max_size,
                generate_mips: true,
                format: self.texture_format,
                premultiply: self.premultiply,
                input_space,
            },
        )
        .map_err(AssetRegistryError::Import)?;
        Ok(EncodedTexture {
            bytes: baked.atex,
            extension: BAKED_TEXTURE_EXTENSION.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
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
        let result = importer.execute(&ctx).expect("standalone import");
        let bytes = fs::read(&result.outputs[0].output_path).expect("read standalone ATEX");

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
        bytes
    }

    fn encode(png: &[u8], target: &ImportTarget, color_space: ColorSpace) -> EncodedTexture {
        AtexTextureEncoder::from_target(target)
            .encode(TextureEncodeRequest {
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
}
