//! Embedded-texture encoding hook.
//!
//! Embedded texture bytes must be turned into a written sub-asset. The emitter
//! delegates that to a [`TextureEncoder`] so a frontend can transcode (e.g. to
//! a GPU-ready format) while the default [`PassthroughEncoder`] writes the
//! bytes unchanged, choosing an extension from the source name or magic bytes.

use std::path::Path;

use acacia_asset::AssetRegistryError;

use crate::document::ColorSpace;

/// A request to encode one embedded texture.
pub struct TextureEncodeRequest<'a> {
    pub bytes: &'a [u8],
    pub color_space: ColorSpace,
    /// Original file name (with extension when known).
    pub suggested_name: Option<&'a str>,
}

/// The encoded bytes plus the file extension the emitter uses in the
/// `texture/{i}.{ext}` sub-asset fragment.
pub struct EncodedTexture {
    pub bytes: Vec<u8>,
    pub extension: String,
}

/// Encodes embedded texture bytes into a written sub-asset.
pub trait TextureEncoder {
    fn encode(
        &self,
        request: TextureEncodeRequest<'_>,
    ) -> Result<EncodedTexture, AssetRegistryError>;
}

/// Writes embedded texture bytes verbatim, deriving the extension from the
/// source name or, failing that, the leading magic bytes.
pub struct PassthroughEncoder;

impl TextureEncoder for PassthroughEncoder {
    fn encode(
        &self,
        request: TextureEncodeRequest<'_>,
    ) -> Result<EncodedTexture, AssetRegistryError> {
        Ok(EncodedTexture {
            extension: passthrough_extension(request.suggested_name.unwrap_or(""), request.bytes)
                .to_string(),
            bytes: request.bytes.to_vec(),
        })
    }
}

fn passthrough_extension(reference: &str, bytes: &[u8]) -> &'static str {
    match Path::new(reference)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => return "png",
        Some("jpg" | "jpeg") => return "jpg",
        Some("tga") => return "tga",
        Some("bmp") => return "bmp",
        Some("gif") => return "gif",
        Some("webp") => return "webp",
        Some("tif" | "tiff") => return "tiff",
        _ => {}
    }

    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "jpg"
    } else if bytes.starts_with(b"BM") {
        "bmp"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "webp"
    } else {
        "png"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_prefers_source_name() {
        let encoded = PassthroughEncoder
            .encode(TextureEncodeRequest {
                bytes: b"not really an image",
                color_space: ColorSpace::Srgb,
                suggested_name: Some("textures/hair.TGA"),
            })
            .unwrap();
        assert_eq!(encoded.extension, "tga");
        assert_eq!(encoded.bytes, b"not really an image");
    }

    #[test]
    fn extension_falls_back_to_magic_bytes() {
        let png = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0, 1, 2];
        let encoded = PassthroughEncoder
            .encode(TextureEncodeRequest {
                bytes: &png,
                color_space: ColorSpace::Linear,
                suggested_name: None,
            })
            .unwrap();
        assert_eq!(encoded.extension, "png");
    }
}
