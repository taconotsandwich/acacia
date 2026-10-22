pub use acacia_script_rs::editor::{AssetChangeEvent, AssetChangeKind, AssetChanges, AssetId};
use serde::Deserialize;

pub trait AssetPostprocessor {
    fn on_postprocess_all_assets(&mut self, _changes: &AssetChanges<'_>) -> Result<(), String> {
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
    fn event(&self) -> Result<AssetChangeEvent<'_>, String> {
        let kind = match self.kind.as_str() {
            "imported" => AssetChangeKind::Imported,
            "moved" => AssetChangeKind::Moved,
            "deleted" => AssetChangeKind::Deleted,
            other => return Err(format!("Unknown asset change kind '{other}'")),
        };
        let old_path = self.old_path.as_deref();
        if kind == AssetChangeKind::Moved && old_path.is_none_or(str::is_empty) {
            return Err("A moved asset must include its previous path".into());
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
) -> Result<String, String> {
    let changes: Vec<Change> =
        serde_json::from_str(arguments).map_err(|error| error.to_string())?;
    let events = changes
        .iter()
        .map(Change::event)
        .collect::<Result<Vec<_>, _>>()?;
    T::default().on_postprocess_all_assets(&AssetChanges { changes: &events })?;
    Ok(String::new())
}
