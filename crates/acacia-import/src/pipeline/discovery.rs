use std::path::{Path, PathBuf};

use acacia_asset::AssetRegistryError;
use acacia_fs::{walk_files, SymlinkPolicy, WalkOptions};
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
            .filter(|file_path| {
                let relative = file_path
                    .strip_prefix(&self.asset_dir)
                    .expect("discovered sources lie below the asset root");
                self.importer_registry.has_importer_for_file(relative)
            })
            .collect())
    }
}

/// Recursively collect all files under a directory, skipping hidden
/// (dot-prefixed) files and directories. Tool caches living inside the asset
/// tree, most notably the `assets/scripts/csharp/.vs/` an IDE leaves beside the game
/// `.csproj`, must never be indexed as project assets. A symlink anywhere in
/// the tree is rejected: an asset source must name a real file inside the
/// project.
fn collect_files(dir: &Path) -> Result<Vec<PathBuf>, AssetRegistryError> {
    walk_files(
        dir,
        WalkOptions::default()
            .skip_hidden()
            .symlinks(SymlinkPolicy::Reject),
    )
    .map_err(|error| match error.kind() {
        std::io::ErrorKind::InvalidData => {
            AssetRegistryError::Import(format!("asset discovery rejects {error}"))
        }
        _ => AssetRegistryError::from(error),
    })
}
