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
        asset_ids_by_key(&self.registry)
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

fn asset_ids_by_key(registry: &acacia_asset::AssetRegistry) -> BTreeMap<AssetKey, AssetId> {
    registry
        .all_entries()
        .iter()
        .map(|entry| (entry.key().clone(), entry.id()))
        .collect()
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
#[path = "../tests/pipeline/paths/mod.rs"]
mod tests;
