pub use acacia_script_rs::editor::AssetId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetChanges {
    pub imported: Vec<AssetId>,
    pub removed: Vec<AssetId>,
}

pub trait AssetPostprocessor {
    fn on_postprocess_all_assets(&mut self, _changes: &AssetChanges) -> Result<(), String> {
        Ok(())
    }
}

pub fn run_asset_postprocessor<T: AssetPostprocessor + Default>(
    arguments: &str,
) -> Result<String, String> {
    let changes = serde_json::from_str(arguments).map_err(|error| error.to_string())?;
    T::default().on_postprocess_all_assets(&changes)?;
    Ok(String::new())
}
