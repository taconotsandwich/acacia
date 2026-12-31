use std::{
    collections::BTreeMap,
    ffi::OsString,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use acacia_asset::{AssetKey, AssetRegistryError, ImportAnalyzeRequest, ImporterSettings};
use acacia_core::AssetId;

use super::ImportPipeline;

impl ImportPipeline {
    pub(super) fn canonical_import_source(&self, path: &Path) -> Result<PathBuf, AssetRegistryError> {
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
        let relative = strip_asset_dir(&self.asset_dir, path)?;
        if relative.as_os_str().is_empty() {
            return Err(self.invalid_import_source(path));
        }
        canonical_project_relative_path(&relative, path, "import source")
    }

    pub(crate) fn registry_asset_path(&self, path: &Path) -> Result<String, AssetRegistryError> {
        Ok(format!("assets/{}", self.relative_asset_path(path)?))
    }

    pub(crate) fn is_asset_dir(&self, path: &Path) -> bool {
        strip_asset_dir(&self.asset_dir, path).is_ok_and(|relative| relative.as_os_str().is_empty())
    }

    fn invalid_import_source(&self, path: &Path) -> AssetRegistryError {
        AssetRegistryError::InvalidImportSourcePath {
            source_path: path.to_path_buf(),
            asset_root: self.asset_dir.clone(),
        }
    }

    /// The id of every registry entry by its key, as each analysis request
    /// carries it. It reads the whole registry, so a pass over many sources
    /// builds it once and hands it to `analyze_request` for each: the
    /// requests share it, and each worker is sent it once.
    pub(super) fn asset_ids_by_key(&self) -> Arc<BTreeMap<AssetKey, AssetId>> {
        #[cfg(test)]
        ASSET_ID_MAP_BUILDS.with(|builds| builds.set(builds.get() + 1));
        Arc::new(asset_ids_by_key(&self.registry))
    }

    /// The request to analyze one source, with `asset_ids_by_key` as the
    /// registry stands.
    pub(super) fn analyze_request(
        &self,
        asset_id: AssetId,
        registry_path: &str,
        source_path: &Path,
        settings: ImporterSettings,
        asset_ids_by_key: &Arc<BTreeMap<AssetKey, AssetId>>,
    ) -> Result<ImportAnalyzeRequest, AssetRegistryError> {
        let source_key =
            AssetKey::project(registry_path).map_err(|error| AssetRegistryError::InvalidAssetKey(error.to_string()))?;
        Ok(ImportAnalyzeRequest::new(
            asset_id,
            source_key,
            source_path.to_string_lossy(),
            self.asset_dir.to_string_lossy(),
            settings,
            self.target.clone(),
            Arc::clone(asset_ids_by_key),
        )?)
    }
}

#[cfg(test)]
thread_local! {
    /// The maps `ImportPipeline::asset_ids_by_key` has built on this thread.
    pub(super) static ASSET_ID_MAP_BUILDS: core::cell::Cell<usize> = const { core::cell::Cell::new(0) };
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

fn strip_asset_dir(asset_dir: &Path, path: &Path) -> Result<PathBuf, AssetRegistryError> {
    let invalid = || AssetRegistryError::InvalidImportSourcePath {
        source_path: path.to_path_buf(),
        asset_root: asset_dir.to_path_buf(),
    };
    if !path.is_absolute() || !path_is_normalized(path) {
        return Err(invalid());
    }
    if let Ok(relative) = path.strip_prefix(asset_dir) {
        return Ok(relative.to_path_buf());
    }
    let resolved = resolve_existing_ancestor(path).ok_or_else(invalid)?;
    resolved
        .strip_prefix(asset_dir)
        .map(Path::to_path_buf)
        .map_err(|_| invalid())
}

/// Canonicalize the nearest existing ancestor of `path` and re-attach missing
/// trailing components so removed paths reached through an OS alias (such as
/// `/var` -> `/private/var` on macOS) match the canonical asset root.
fn resolve_existing_ancestor(path: &Path) -> Option<PathBuf> {
    let mut ancestor = path;
    let mut suffix = Vec::<OsString>::new();
    loop {
        match ancestor.canonicalize() {
            Ok(mut canonical) => {
                for component in suffix.iter().rev() {
                    canonical.push(component);
                }
                return Some(canonical);
            }
            Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                suffix.push(ancestor.file_name()?.to_owned());
                ancestor = ancestor.parent()?;
            }
            Err(_) => return None,
        }
    }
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
    let relative = relative
        .to_str()
        .ok_or_else(|| AssetRegistryError::Import(format!("{kind} path `{}` is not UTF-8", full_path.display())))?;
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
