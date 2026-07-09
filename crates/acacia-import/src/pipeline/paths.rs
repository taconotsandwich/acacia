use std::{collections::HashMap, path::Path};

use acacia_core::AssetId;

use super::ImportPipeline;

impl ImportPipeline {
    pub(super) fn relative_asset_path(&self, path: &Path) -> String {
        path.strip_prefix(&self.asset_dir)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }

    pub(super) fn asset_ids_by_path(&self) -> HashMap<String, AssetId> {
        self.registry
            .all_entries()
            .iter()
            .map(|entry| (entry.path.clone(), entry.id))
            .collect()
    }
}
