//! Vector images: an SVG drawing as its import left it.
//!
//! The import settles everything SVG leaves to a renderer -- styles, `use`
//! references, transforms, strokes and dashes -- into closed outlines, each
//! filled with one colour by one fill rule. The runtime gets that list, back
//! to front, beside the drawing's natural size, so painting one is filling
//! paths, which is what a `vector-path` already does.

use acacia_binary::typed_payload;
use acacia_core::{Asset, Color, Resource};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use serde::{Deserialize, Serialize};

/// The version of the bytes a vector image import writes.
pub const UI_VECTOR_IMAGE_SCHEMA_VERSION: u32 = 1;

/// One imported SVG drawing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UiVectorImage {
    /// Its natural size in CSS pixels, which is what object-fit fits.
    pub size: [f32; 2],
    /// What it paints, back to front.
    pub shapes: Vec<UiVectorShape>,
}

/// One filled outline of a drawing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UiVectorShape {
    /// SVG path data in the drawing's own pixels, every transform applied.
    pub path: String,
    /// Whether the inside is decided even-odd rather than non-zero.
    pub even_odd: bool,
    /// The straight-alpha sRGB colour inside the outline, its opacity folded
    /// into alpha.
    pub color: Color,
}

impl Resource for UiVectorImage {}

impl Asset for UiVectorImage {
    const TYPE_NAME: &'static str = "acacia.uicore.uivectorimage";
}

/// Why bytes describe no vector image.
#[derive(Debug, thiserror::Error)]
pub enum UiVectorImageError {
    #[error("vector image encode failed: {0}")]
    Encode(String),
    #[error("vector image decode failed: {0}")]
    Decode(String),
    #[error("vector image schema {found} is not the supported schema {expected}")]
    UnsupportedSchemaVersion { found: u32, expected: u32 },
    #[error("vector image is invalid: {0}")]
    Invalid(&'static str),
}

#[cfg(any(feature = "authoring", test))]
#[derive(Serialize)]
struct PayloadRef<'a> {
    schema_version: u32,
    image: &'a UiVectorImage,
}

#[derive(Deserialize)]
struct Payload {
    schema_version: u32,
    image: UiVectorImage,
}

impl UiVectorImage {
    /// The image as the bytes an import writes.
    #[cfg(any(feature = "authoring", test))]
    pub fn to_bytes(&self) -> Result<Vec<u8>, UiVectorImageError> {
        self.validate()?;
        let payload = PayloadRef {
            schema_version: UI_VECTOR_IMAGE_SCHEMA_VERSION,
            image: self,
        };
        typed_payload::encode(Self::TYPE_NAME, &payload).map_err(|error| UiVectorImageError::Encode(error.to_string()))
    }

    /// The image `bytes` describe, or why they describe none.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, UiVectorImageError> {
        let (version, _) = typed_payload::decode_prefix::<u32>(Self::TYPE_NAME, bytes)
            .map_err(|error| UiVectorImageError::Decode(error.to_string()))?;
        if version != UI_VECTOR_IMAGE_SCHEMA_VERSION {
            return Err(UiVectorImageError::UnsupportedSchemaVersion {
                found: version,
                expected: UI_VECTOR_IMAGE_SCHEMA_VERSION,
            });
        }
        let Payload {
            schema_version: _schema_version,
            image,
        } = typed_payload::decode(Self::TYPE_NAME, bytes)
            .map_err(|error| UiVectorImageError::Decode(error.to_string()))?;
        image.validate()?;
        Ok(image)
    }

    /// A size paint can fit and colours it can blend; path data is checked
    /// where it is parsed, which is paint.
    fn validate(&self) -> Result<(), UiVectorImageError> {
        if !self.size.iter().all(|side| side.is_finite() && *side > 0.0) {
            return Err(UiVectorImageError::Invalid("its size must be finite and positive"));
        }
        let finite = |shape: &UiVectorShape| {
            [shape.color.r, shape.color.g, shape.color.b, shape.color.a]
                .into_iter()
                .all(f32::is_finite)
        };
        if !self.shapes.iter().all(finite) {
            return Err(UiVectorImageError::Invalid("its colours must be finite"));
        }
        Ok(())
    }
}

/// Loads the bytes a vector image import wrote.
pub struct UiVectorImageLoader;

impl AssetLoader for UiVectorImageLoader {
    type Asset = UiVectorImage;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<UiVectorImage, AssetError> {
        UiVectorImage::from_bytes(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["svg"]
    }
}

#[cfg(test)]
#[path = "tests/vector/mod.rs"]
mod tests;
