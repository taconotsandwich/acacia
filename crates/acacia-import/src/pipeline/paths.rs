use std::{
    collections::BTreeMap,
    path::{Component, Path},
};

use acacia_asset::{AssetKey, AssetRegistryError, ImportAnalyzeRequest, ImporterSettings};
use acacia_core::AssetId;

use super::ImportPipeline;

impl ImportPipeline {
    pub(super) fn relative_asset_path(&self, path: &Path) -> Result<String, AssetRegistryError> {
        if !path_is_normalized(&self.asset_dir) || !path_is_normalized(path) {
            return Err(AssetRegistryError::InvalidImportSourcePath {
                source_path: path.to_path_buf(),
                asset_root: self.asset_dir.clone(),
            });
        }
        let relative = path
            .strip_prefix(&self.asset_dir)
            .ok()
            .filter(|relative| path_is_normalized(relative))
            .ok_or_else(|| AssetRegistryError::InvalidImportSourcePath {
                source_path: path.to_path_buf(),
                asset_root: self.asset_dir.clone(),
            })?;
        Ok(relative.to_string_lossy().replace('\\', "/"))
    }

    pub(super) fn registry_asset_path(&self, path: &Path) -> Result<String, AssetRegistryError> {
        Ok(format!("assets/{}", self.relative_asset_path(path)?))
    }

    pub(super) fn asset_ids_by_key(&self) -> BTreeMap<AssetKey, AssetId> {
        self.registry
            .all_entries()
            .iter()
            .map(|entry| (entry.key().clone(), entry.id()))
            .collect()
    }

    pub(super) fn analyze_request(
        &self,
        asset_id: AssetId,
        registry_path: &str,
        source_path: &Path,
        settings: ImporterSettings,
    ) -> Result<ImportAnalyzeRequest, AssetRegistryError> {
        let source_key = AssetKey::project(registry_path)
            .map_err(|error| AssetRegistryError::InvalidAssetKey(error.to_string()))?;
        Ok(ImportAnalyzeRequest::new(
            asset_id,
            source_key,
            source_path.to_string_lossy(),
            self.asset_dir.to_string_lossy(),
            settings,
            self.target.clone(),
            self.asset_ids_by_key(),
        )?)
    }
}

fn path_is_normalized(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && !path
            .components()
            .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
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
        let source_id = AssetId::new();
        let sprite_id = AssetId::subasset(source_id, "sprite/idle_down_0");
        let registry = AssetRegistry::from_toml(&format!(
            r#"
schema = 2

[[assets]]
id = "{source_id}"
path = "assets/sprites/agent.png"
key = "project://assets/sprites/agent.png"
type_name = "Texture"
labels = []

[assets.importer]
importer_id = "image"

[assets.importer.settings]

[[assets]]
id = "{sprite_id}"
path = "assets/sprites/agent.png#sprite/idle_down_0"
key = "project://assets/sprites/agent.png#sprite/idle_down_0"
type_name = "Sprite"
labels = []
"#
        ))
        .unwrap();
        let mut pipeline = crate::ImporterRegistry::new().into_pipeline("/project");
        pipeline.asset_dir = std::path::PathBuf::from("/project/assets");
        pipeline.registry = registry;

        let paths = pipeline.asset_ids_by_key();
        let source_key = AssetKey::parse("project://assets/sprites/agent.png").unwrap();
        let key = AssetKey::parse("project://assets/sprites/agent.png#sprite/idle_down_0").unwrap();
        assert_eq!(paths.get(&source_key), Some(&source_id));
        assert_eq!(paths.get(&key), Some(&sprite_id));
        assert_eq!(paths.len(), 2);
    }

    #[test]
    fn strict_import_input_paths_reject_source_outside_asset_root() {
        let pipeline = crate::ImporterRegistry::new().into_pipeline("/project");

        for path in [
            Path::new("/project/external.bin"),
            Path::new("/project/assets/../external.bin"),
        ] {
            assert!(matches!(
                pipeline.registry_asset_path(path),
                Err(AssetRegistryError::InvalidImportSourcePath { .. })
            ));
        }
    }
}
