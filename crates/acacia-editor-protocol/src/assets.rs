use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

/// Largest edge accepted for an editor RGBA8 image across C#, wire routes and
/// UI upload. Matches the viewport/preview 4096px dimension limit.
pub const MAX_EDITOR_IMAGE_EDGE: u32 = 4096;

/// Largest raw RGBA8 byte payload accepted for an editor image so its base64
/// wire form stays well within [`crate::callback::MAX_MESSAGE_BYTES`].
pub const MAX_EDITOR_IMAGE_BYTES: usize = crate::agentic::MAX_RUN_MAX_BYTES;

/// Failure validating editor RGBA8 image dimensions or pixel payload length.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum EditorImageValidationError {
    #[error("Editor image dimensions {width}x{height} must each be in 1..={MAX_EDITOR_IMAGE_EDGE}.")]
    InvalidDimensions { width: u32, height: u32 },
    #[error("Editor image requires {bytes} bytes, exceeding the {limit}-byte limit.")]
    PayloadTooLarge { bytes: u64, limit: usize },
    #[error("Editor image pixel length {found} does not match expected {expected} bytes.")]
    ByteLengthMismatch { expected: usize, found: usize },
}

/// Validate an editor image's dimensions and return its expected RGBA8 byte
/// length. Arithmetic runs in `u64` so large dimensions never overflow.
pub fn validate_editor_image_size(width: u32, height: u32) -> Result<usize, EditorImageValidationError> {
    if width == 0 || height == 0 || width > MAX_EDITOR_IMAGE_EDGE || height > MAX_EDITOR_IMAGE_EDGE {
        return Err(EditorImageValidationError::InvalidDimensions { width, height });
    }
    let bytes = u64::from(width) * u64::from(height) * 4;
    if bytes > MAX_EDITOR_IMAGE_BYTES as u64 {
        return Err(EditorImageValidationError::PayloadTooLarge {
            bytes,
            limit: MAX_EDITOR_IMAGE_BYTES,
        });
    }
    Ok(bytes as usize)
}

/// Validate an editor RGBA8 image's dimensions and exact tightly-packed pixel
/// buffer length.
pub fn validate_editor_image(width: u32, height: u32, pixels: &[u8]) -> Result<(), EditorImageValidationError> {
    let expected = validate_editor_image_size(width, height)?;
    if pixels.len() != expected {
        return Err(EditorImageValidationError::ByteLengthMismatch {
            expected,
            found: pixels.len(),
        });
    }
    Ok(())
}

/// Wire form of an editor RGBA8 image (sRGB, straight alpha, top-to-bottom
/// tightly packed rows) carried over a route argument.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EditorImageWire {
    pub width: u32,
    pub height: u32,
    pub pixels_base64: String,
}

/// The operation an asset change describes.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum AssetChangeKind {
    Imported,
    Moved,
    Deleted,
}

impl AssetChangeKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Imported => "imported",
            Self::Moved => "moved",
            Self::Deleted => "deleted",
        }
    }

    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "imported" => Some(Self::Imported),
            "moved" => Some(Self::Moved),
            "deleted" => Some(Self::Deleted),
            _ => None,
        }
    }
}

/// One changed asset; a move includes its previous path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AssetChangeEvent<'a> {
    pub kind: AssetChangeKind,
    pub asset: AssetId,
    pub path: &'a str,
    pub old_path: Option<&'a str>,
}

/// The typed changes passed to asset postprocessors and editor events.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AssetChanges<'a> {
    pub changes: &'a [AssetChangeEvent<'a>],
}

/// The asset a preview provider is asked to preview.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetPreviewAsset {
    pub id: String,
    /// The asset's path in the project.
    pub path: String,
    pub kind: String,
    /// The data type of a data asset, and `None` for a source file.
    pub data_type: Option<String>,
    /// Changes when the asset is imported again.
    pub revision: String,
}

/// One asset preview to open.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AssetPreviewRequest {
    /// Names this preview in every later call and answer. It is never reused.
    pub request: u64,
    /// The open project's root directory.
    pub project: String,
    pub asset: AssetPreviewAsset,
}

/// How far an asset preview provider has come.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum AssetPreviewState {
    /// Not done yet: the editor polls on every tick.
    Pending,
    /// Done: the panel shows this text. An empty `detail` shows the provider's
    /// name instead.
    Ready {
        #[serde(default)]
        detail: String,
        #[serde(default)]
        message: String,
    },
}

/// A provider's answer about one preview.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AssetPreviewAnswer {
    pub request: u64,
    #[serde(flatten)]
    pub state: AssetPreviewState,
}

impl AssetPreviewAnswer {
    pub fn pending(request: u64) -> Self {
        Self {
            request,
            state: AssetPreviewState::Pending,
        }
    }

    pub fn ready(request: u64, detail: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            request,
            state: AssetPreviewState::Ready {
                detail: detail.into(),
                message: message.into(),
            },
        }
    }
}

#[cfg(test)]
#[path = "tests/assets.rs"]
mod tests;
