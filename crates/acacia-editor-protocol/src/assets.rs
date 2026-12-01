use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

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
