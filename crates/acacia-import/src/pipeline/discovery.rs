use std::path::{Path, PathBuf};

use acacia_asset::AssetRegistryError;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::failure::project_failure;
use super::ImportPipeline;

impl ImportPipeline {
    pub(super) fn discover_importable_files(&self) -> Result<Vec<PathBuf>, ImportFailure> {
        let files = collect_files(&self.asset_dir).map_err(|error| {
            let kind = match &error {
                AssetRegistryError::Io(_) => ImportFailureKind::Io,
                _ => ImportFailureKind::InvalidInput,
            };
            project_failure(
                &self.project_root,
                &self.target,
                ImportFailurePhase::Preparation,
                kind,
                error,
            )
        })?;
        Ok(files
            .into_iter()
            .filter(|file_path| self.importer_registry.has_importer_for_file(file_path))
            .collect())
    }
}

/// Recursively collect all files under a directory, skipping hidden
/// (dot-prefixed) files and directories. Tool caches living inside the asset
/// tree, most notably the script build's `assets/scripts/.acacia-cache/`
/// `obj/` artifacts, must never be indexed as project assets.
fn collect_files(dir: &Path) -> Result<Vec<PathBuf>, AssetRegistryError> {
    let mut files = Vec::new();
    collect_files_inner(dir, &mut files)?;
    files.sort_by_key(|path| path.to_string_lossy().to_string());
    Ok(files)
}

fn collect_files_inner(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), AssetRegistryError> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if is_hidden(&path) {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            return Err(AssetRegistryError::Import(format!(
                "asset discovery rejects noncanonical symlink `{}`",
                path.display()
            )));
        }
        if file_type.is_dir() {
            collect_files_inner(&path, files)?;
        } else if file_type.is_file() {
            files.push(path);
        }
    }
    Ok(())
}

/// True for dot-prefixed file or directory names (`.acacia-cache`,
/// `.gitignore`, ...).
fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.'))
}
