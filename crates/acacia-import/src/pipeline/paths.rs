use std::{collections::BTreeMap, path::Path};

use acacia_asset::AssetKey;
use acacia_core::AssetId;

use super::ImportPipeline;

impl ImportPipeline {
    pub(super) fn relative_asset_path(&self, path: &Path) -> String {
        path.strip_prefix(&self.asset_dir)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }

    pub(super) fn registry_asset_path(&self, path: &Path) -> String {
        format!("assets/{}", self.relative_asset_path(path))
    }

    pub(super) fn asset_ids_by_path(&self) -> BTreeMap<AssetKey, AssetId> {
        self.registry
            .all_entries()
            .iter()
            .filter_map(|entry| entry.key.as_ref().map(|key| (key.clone(), entry.id)))
            .collect()
    }
}

pub(super) fn source_path_from_registry_path(path: &str) -> Option<&str> {
    let source_path = path.split_once('#').map(|(path, _)| path).unwrap_or(path);
    source_path.strip_prefix("assets/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::AssetRegistry;

    #[test]
    fn asset_path_lookup_contains_only_canonical_project_keys() {
        let sprite_id = AssetId::new();
        let registry = AssetRegistry::from_toml(&format!(
            r#"
schema = 1

[[assets]]
id = "{sprite_id}"
path = "assets/sprites/agent.png#sprite/idle_down_0"
key = "project://assets/sprites/agent.png#sprite/idle_down_0"
type_name = "Sprite"
labels = []
"#
        ))
        .unwrap();
        let mut pipeline = ImportPipeline::new("/project/assets", "/tmp/cache");
        pipeline.registry = registry;

        let paths = pipeline.asset_ids_by_path();
        let key = AssetKey::parse("project://assets/sprites/agent.png#sprite/idle_down_0").unwrap();
        assert_eq!(paths.get(&key), Some(&sprite_id));
        assert_eq!(paths.len(), 1);
    }
}
