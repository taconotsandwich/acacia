use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
};

use acacia_asset::{AssetKey, AssetRegistryError, ImportAnalyzeRequest, ImporterSettings};
use acacia_core::AssetId;

use super::ImportPipeline;

impl ImportPipeline {
    pub(super) fn canonical_import_source(
        &self,
        path: &Path,
    ) -> Result<PathBuf, AssetRegistryError> {
        if !path.is_absolute() || !path_is_normalized(path) {
            return Err(self.invalid_import_source(path));
        }
        if path
            .symlink_metadata()
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(false)
        {
            return Err(AssetRegistryError::Import(format!(
                "import rejects noncanonical symlink `{}`",
                path.display()
            )));
        }
        let canonical = path.canonicalize()?;
        if !canonical.starts_with(&self.asset_dir) || canonical == self.asset_dir {
            return Err(self.invalid_import_source(path));
        }
        Ok(canonical)
    }

    pub(super) fn relative_asset_path(&self, path: &Path) -> Result<String, AssetRegistryError> {
        if !path.is_absolute() || !path_is_normalized(path) {
            return Err(self.invalid_import_source(path));
        }
        let relative = path
            .strip_prefix(&self.asset_dir)
            .map_err(|_| self.invalid_import_source(path))?;
        if relative.as_os_str().is_empty() {
            return Err(self.invalid_import_source(path));
        }
        canonical_project_relative_path(relative, path, "import source")
    }

    pub(crate) fn registry_asset_path(&self, path: &Path) -> Result<String, AssetRegistryError> {
        Ok(format!("assets/{}", self.relative_asset_path(path)?))
    }

    fn invalid_import_source(&self, path: &Path) -> AssetRegistryError {
        AssetRegistryError::InvalidImportSourcePath {
            source_path: path.to_path_buf(),
            asset_root: self.asset_dir.clone(),
        }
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

pub(super) fn canonical_project_relative_path(
    relative: &Path,
    full_path: &Path,
    kind: &str,
) -> Result<String, AssetRegistryError> {
    if relative.as_os_str().is_empty() || relative.is_absolute() || !path_is_normalized(relative) {
        return Err(AssetRegistryError::Import(format!(
            "{kind} path `{}` is not a normalized project-relative path",
            full_path.display()
        )));
    }
    let relative = relative.to_str().ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "{kind} path `{}` is not UTF-8",
            full_path.display()
        ))
    })?;
    #[cfg(not(windows))]
    if relative.contains('\\') {
        return Err(AssetRegistryError::Import(format!(
            "{kind} path `{}` contains a backslash, which is not canonical on this platform",
            full_path.display()
        )));
    }
    #[cfg(windows)]
    let relative = relative.replace('\\', "/");
    Ok(relative.to_owned())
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
        let mut pipeline = crate::ImporterRegistry::new("acacia-test-engine")
            .unwrap()
            .into_pipeline("/project");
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
        let pipeline = crate::ImporterRegistry::new("acacia-test-engine")
            .unwrap()
            .into_pipeline("/project");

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

    #[cfg(not(windows))]
    #[test]
    fn relative_asset_paths_reject_unix_backslash_collisions() {
        let pipeline = crate::ImporterRegistry::new("acacia-test-engine")
            .unwrap()
            .into_pipeline("/project");
        let error = pipeline
            .relative_asset_path(Path::new(r"/project/assets/nested\asset.txt"))
            .expect_err("Unix backslash name must not alias a path separator");
        assert!(error.to_string().contains("contains a backslash"));
    }
}
