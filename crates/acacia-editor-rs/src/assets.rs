use std::fmt;

use acacia_core::AssetId;
use acacia_editor_protocol::assets::{AssetChangeEvent, AssetChangeKind, AssetChanges};
use serde::Deserialize;

/// Why running a Rust [`AssetPostprocessor`] callback failed.
#[derive(Debug)]
pub enum AssetPostprocessorError {
    DecodeChanges(serde_json::Error),
    UnknownChangeKind { kind: String },
    MissingPreviousPath,
    PostprocessorFailed(Box<dyn std::error::Error + Send + Sync>),
}

impl fmt::Display for AssetPostprocessorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DecodeChanges(error) => fmt::Display::fmt(error, f),
            Self::UnknownChangeKind { kind } => write!(f, "Unknown asset change kind '{kind}'"),
            Self::MissingPreviousPath => f.write_str("A moved asset must include its previous path"),
            Self::PostprocessorFailed(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for AssetPostprocessorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::DecodeChanges(error) => Some(error),
            Self::PostprocessorFailed(error) => Some(error.as_ref()),
            Self::UnknownChangeKind { .. } | Self::MissingPreviousPath => None,
        }
    }
}

pub trait AssetPostprocessor {
    fn on_postprocess_all_assets(
        &mut self,
        _changes: &AssetChanges<'_>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
}

/// One change as the native editor sends it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Change {
    kind: String,
    asset: AssetId,
    path: String,
    old_path: Option<String>,
}

impl Change {
    fn event(&self) -> Result<AssetChangeEvent<'_>, AssetPostprocessorError> {
        let kind =
            AssetChangeKind::from_wire(&self.kind).ok_or_else(|| AssetPostprocessorError::UnknownChangeKind {
                kind: self.kind.clone(),
            })?;
        let old_path = self.old_path.as_deref();
        if kind == AssetChangeKind::Moved && old_path.is_none_or(str::is_empty) {
            return Err(AssetPostprocessorError::MissingPreviousPath);
        }
        Ok(AssetChangeEvent {
            kind,
            asset: self.asset,
            path: &self.path,
            old_path,
        })
    }
}

pub fn run_asset_postprocessor<T: AssetPostprocessor + Default>(
    arguments: &str,
) -> Result<String, AssetPostprocessorError> {
    let changes: Vec<Change> = serde_json::from_str(arguments).map_err(AssetPostprocessorError::DecodeChanges)?;
    let events = changes.iter().map(Change::event).collect::<Result<Vec<_>, _>>()?;
    T::default()
        .on_postprocess_all_assets(&AssetChanges { changes: &events })
        .map_err(AssetPostprocessorError::PostprocessorFailed)?;
    Ok(String::new())
}
