//! ATEX encoder for embedded model textures.
//!
//! FBX and glTF frontends surface embedded textures as raw PNG/JPEG bytes. The
//! format crates default to `PassthroughEncoder`, which writes those bytes
//! verbatim, so an embedded texture bypasses the ATEX compression a standalone
//! image file gets. The asset pipeline injects [`AtexTextureEncoder`] instead,
//! routing the same pixels through the shared texture baking
//! path so a model's embedded texture is byte-identical to the same opaque
//! image, of whole-block extent, imported as a loose file under the exact
//! target. The encoder premultiplies alpha and keeps the target codec at any
//! extent, where a loose texture keeps straight alpha and keeps an extent of
//! partial blocks as RGBA8.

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
    /// premultiplied alpha.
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
#[path = "tests/atex_texture_encoder/mod.rs"]
mod tests;
