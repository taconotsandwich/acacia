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
        let entries = self.registry.all_entries();
        let mut asset_ids = entries
            .iter()
            .map(|entry| (entry.path.clone(), entry.id))
            .collect::<HashMap<_, _>>();

        for entry in entries {
            let Some(key) = entry.key.as_ref() else {
                continue;
            };
            let mut key_path = key.path_without_scheme().to_string();
            if let Some(fragment) = key.fragment() {
                key_path.push('#');
                key_path.push_str(fragment);
            }
            asset_ids.entry(key_path.clone()).or_insert(entry.id);
            if let Some(asset_relative) = key_path.strip_prefix("assets/") {
                asset_ids
                    .entry(asset_relative.to_string())
                    .or_insert(entry.id);
            }
        }

        asset_ids
    }
}
