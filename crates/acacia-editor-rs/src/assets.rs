use acacia_core::AssetId;
use acacia_editor_protocol::assets::{AssetChangeEvent, AssetChangeKind, AssetChanges};
use serde::Deserialize;

/// Why running a Rust [`AssetPostprocessor`] callback failed.
#[derive(Debug, thiserror::Error)]
pub enum AssetPostprocessorError {
    #[error("{0}")]
    DecodeChanges(#[source] serde_json::Error),
    #[error("Unknown asset change kind '{kind}'")]
    UnknownChangeKind { kind: String },
    #[error("A moved asset must include its previous path")]
    MissingPreviousPath,
    #[error("{0}")]
    Postprocessor(#[source] Box<dyn std::error::Error + Send + Sync>),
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
        .map_err(AssetPostprocessorError::Postprocessor)?;
    Ok(String::new())
}
