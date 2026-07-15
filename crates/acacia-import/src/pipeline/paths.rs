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

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::AssetRegistry;

    #[test]
    fn asset_path_lookup_includes_asset_root_aliases_from_project_keys() {
        let sprite_id = AssetId::new();
        let registry = AssetRegistry::from_toml(&format!(
            r#"
[[assets]]
id = "{sprite_id}"
path = "assets/sprites/agent.png#sprite/idle_down_0"
key = "project://assets/sprites/agent.png#sprite/idle_down_0"
type_name = "Sprite"
"#
        ))
        .unwrap();
        let mut pipeline = ImportPipeline::new("/project/assets", "/tmp/cache");
        pipeline.registry = registry;

        let paths = pipeline.asset_ids_by_path();
        assert_eq!(
            paths.get("assets/sprites/agent.png#sprite/idle_down_0"),
            Some(&sprite_id)
        );
        assert_eq!(
            paths.get("sprites/agent.png#sprite/idle_down_0"),
            Some(&sprite_id)
        );
    }
}
