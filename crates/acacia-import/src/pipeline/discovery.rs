use std::path::{Path, PathBuf};

use acacia_asset::AssetRegistryError;
use acacia_fs::{SymlinkPolicy, WalkOptions, walk_files_ignoring};
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};
use acacia_project::ignore::{IgnoreError, ProjectIgnore};

use super::ImportPipeline;
use super::failure::project_failure;

impl ImportPipeline {
    pub(super) fn load_project_ignore(&self) -> Result<ProjectIgnore, ImportFailure> {
        ProjectIgnore::load(&self.project_root).map_err(|error| {
            let kind = match &error {
                IgnoreError::ReadDir { .. } | IgnoreError::ReadFile { .. } => ImportFailureKind::IO,
                IgnoreError::ParseRule { .. } => ImportFailureKind::InvalidInput,
            };
            project_failure(
                &self.project_root,
                &self.target,
                ImportFailurePhase::Preparation,
                kind,
                AssetRegistryError::Import(error.to_string()),
            )
        })
    }

    pub(super) fn discover_importable_files(&self, ignore: &ProjectIgnore) -> Result<Vec<PathBuf>, ImportFailure> {
        let script_crates = self
            .importer_registry
            .catalog()
            .script_crates()
            .iter()
            .filter_map(|key| key.path_without_scheme().strip_prefix("assets/"))
            .map(PathBuf::from)
            .collect();
        let files = collect_files(&self.asset_dir, ignore, script_crates).map_err(|error| {
            let kind = match &error {
                AssetRegistryError::IO(_) => ImportFailureKind::IO,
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
/// (dot-prefixed) files and directories as well as anything matched by
/// `.acaciaignore`. Tool caches living inside the asset tree, most notably
/// the `assets/scripts/csharp/.vs/` an IDE leaves beside the game `.csproj`,
/// must never be indexed as project assets. Nor is anything in a script crate
/// directory, given relative to `dir`, read at all: its sources and a build's
/// `target/` belong to the crate. A symlink anywhere else in the tree is
/// rejected: an asset source must name a real file inside the project.
fn collect_files(
    dir: &Path,
    ignore: &ProjectIgnore,
    script_crates: Vec<PathBuf>,
) -> Result<Vec<PathBuf>, AssetRegistryError> {
    walk_files_ignoring(
        dir,
        WalkOptions::default().skip_hidden().symlinks(SymlinkPolicy::Reject),
        ignore.rules().clone(),
        move |below| script_crates.iter().any(|crate_dir| crate_dir == below),
    )
    .map_err(|error| match error.kind() {
        std::io::ErrorKind::InvalidData => AssetRegistryError::Import(format!("asset discovery rejects {error}")),
        _ => AssetRegistryError::from(error),
    })
}
