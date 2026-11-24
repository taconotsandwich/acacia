//! Encoded image bytes a program holds at run time, decoded by their content.
//!
//! [`ImageLoader`](crate::ImageLoader) decodes an asset, whose catalog entry
//! names the file it came from. Bytes a script downloaded or built carry no
//! name, so their content alone picks the decoder: the ATEX magic first, then
//! the signature of a format the runtime image codecs read.

use acacia_loader::AssetError;

use crate::{ATEX_MAGIC, ImageFormat, Texture, load_atex};

/// Why a build without runtime image codecs decodes nothing but ATEX.
pub(crate) const NO_RUNTIME_CODECS: &str = "this build was compiled without runtime image \
     codecs ([build.features].runtime_codecs = false); packed builds expect textures \
     transcoded to ATEX by the asset pipeline";

/// Why [`decode_image`] made no texture.
#[derive(Debug)]
pub enum ImageDecodeError {
    /// The bytes are no ATEX texture, and this build has no runtime image
    /// codecs to decode anything else with.
    NoCodecs,
    /// The bytes are no image this build decodes, or an ATEX texture whose
    /// pixels are block-compressed.
    Invalid(AssetError),
}

impl std::fmt::Display for ImageDecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoCodecs => write!(f, "the bytes are no ATEX texture, and {NO_RUNTIME_CODECS}"),
            Self::Invalid(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ImageDecodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NoCodecs => None,
            Self::Invalid(error) => Some(error),
        }
    }
}

/// Decode `bytes` into an RGBA8 texture, picking the decoder by what they
/// hold.
///
/// ATEX bytes decode as the baked texture they are, mips included, but only
/// an RGBA8 one: a block-compressed texture has no pixels to hand out.
/// Anything else goes to the runtime image codecs, which recognise PNG, JPEG,
/// BMP, GIF (its first frame) and the other formats the workspace enables by
/// their signature, and the result is normalized to RGBA8 the way a loaded
/// source image is. TGA has no signature, so it is not recognised.
pub fn decode_image(bytes: &[u8]) -> Result<Texture, ImageDecodeError> {
    if !bytes.starts_with(ATEX_MAGIC) {
        return decode_source(bytes);
    }
    let texture = load_atex(bytes).map_err(ImageDecodeError::Invalid)?;
    if texture.format != ImageFormat::Rgba8 {
        return Err(ImageDecodeError::Invalid(AssetError::Deserialize(format!(
            "the ATEX texture is block-compressed ({:?}); only an RGBA8 one decodes to pixels",
            texture.format
        ))));
    }
    Ok(texture)
}

#[cfg(feature = "codecs")]
fn decode_source(bytes: &[u8]) -> Result<Texture, ImageDecodeError> {
    image::load_from_memory(bytes)
        .map(rgba8_texture)
        .map_err(|error| ImageDecodeError::Invalid(decode_failure(error)))
}

#[cfg(not(feature = "codecs"))]
fn decode_source(_bytes: &[u8]) -> Result<Texture, ImageDecodeError> {
    Err(ImageDecodeError::NoCodecs)
}

/// A decoded source image as the RGBA8 texture every source image becomes.
#[cfg(feature = "codecs")]
pub(crate) fn rgba8_texture(decoded: image::DynamicImage) -> Texture {
    let rgba = decoded.into_rgba8();
    Texture {
        width: rgba.width(),
        height: rgba.height(),
        format: ImageFormat::Rgba8,
        data: rgba.into_raw(),
        mips: Vec::new(),
    }
}

/// What a source image that would not decode reports.
#[cfg(feature = "codecs")]
pub(crate) fn decode_failure(error: image::ImageError) -> AssetError {
    AssetError::Deserialize(format!("image decode error: {error}"))
}

#[cfg(test)]
#[path = "tests/decode/mod.rs"]
mod tests;
