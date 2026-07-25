use std::collections::HashSet;
use std::path::{Path, PathBuf};

use acacia_asset::{AssetKey, AssetRegistryError};
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::failure::{
    action_failure, project_failure, source_failure, source_materialization_failure,
};
use super::ImportPipeline;

impl ImportPipeline {
    pub(super) fn discover_importable_files(&mut self) -> Result<Vec<PathBuf>, ImportFailure> {
        let before_registry = self.registry.clone();
        let result = self.discover_importable_files_transaction();
        if result.is_err() {
            self.registry = before_registry;
        }
        result
    }

    fn discover_importable_files_transaction(&mut self) -> Result<Vec<PathBuf>, ImportFailure> {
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
        let mut importable_files = files
            .into_iter()
            .filter(|file_path| self.has_importer_for_path(file_path))
            .collect::<Vec<_>>();

        let mut registered_candidates = Vec::new();
        for file_path in &importable_files {
            let registry_path = self.registry_asset_path(file_path).map_err(|error| {
                source_failure(
                    file_path,
                    &self.target,
                    None,
                    None,
                    None,
                    ImportFailurePhase::Preparation,
                    ImportFailureKind::InvalidInput,
                    error,
                )
            })?;
            let source_key = AssetKey::project(&registry_path).map_err(|error| {
                source_failure(
                    file_path,
                    &self.target,
                    None,
                    None,
                    None,
                    ImportFailurePhase::Preparation,
                    ImportFailureKind::InvalidInput,
                    AssetRegistryError::InvalidAssetKey(error.to_string()),
                )
            })?;
            if self.registry.lookup_by_path(&registry_path).is_none() {
                self.register_imported_source(file_path, &registry_path)
                    .map_err(|error| {
                        source_failure(
                            file_path,
                            &self.target,
                            Some(&source_key),
                            None,
                            None,
                            ImportFailurePhase::Preparation,
                            ImportFailureKind::InvalidInput,
                            error,
                        )
                    })?;
                let asset_id = self
                    .registry
                    .lookup_by_path(&registry_path)
                    .expect("the imported source was registered")
                    .id();
                registered_candidates.push((file_path.clone(), asset_id));
            }
        }

        let claimed_inputs = self.claimed_importer_inputs(&importable_files)?;
        importable_files.retain(|path| !claimed_inputs.contains(path));
        for (path, asset_id) in registered_candidates {
            if claimed_inputs.contains(&path) {
                let _ = self.registry.remove(asset_id);
            }
        }

        importable_files.sort_by(|a, b| {
            self.import_stage(a)
                .cmp(&self.import_stage(b))
                .then_with(|| a.to_string_lossy().cmp(&b.to_string_lossy()))
        });

        Ok(importable_files)
    }

    fn claimed_importer_inputs(
        &self,
        importable_files: &[PathBuf],
    ) -> Result<HashSet<PathBuf>, ImportFailure> {
        let mut claimed = HashSet::new();
        for file_path in importable_files {
            let registry_path = self.registry_asset_path(file_path).map_err(|error| {
                source_failure(
                    file_path,
                    &self.target,
                    None,
                    None,
                    None,
                    ImportFailurePhase::Preparation,
                    ImportFailureKind::InvalidInput,
                    error,
                )
            })?;
            let entry = self
                .registry
                .lookup_by_path(&registry_path)
                .ok_or_else(|| {
                    source_failure(
                        file_path,
                        &self.target,
                        None,
                        None,
                        None,
                        ImportFailurePhase::Preparation,
                        ImportFailureKind::SourceNotFound,
                        AssetRegistryError::Import(format!(
                            "registered import source '{registry_path}' is missing"
                        )),
                    )
                })?;
            self.importer_registry
                .validate_registry_entry(entry)
                .map_err(|error| {
                    source_failure(
                        file_path,
                        &self.target,
                        Some(entry.key()),
                        Some(entry.id()),
                        entry.importer().map(|binding| binding.importer_id()),
                        ImportFailurePhase::Preparation,
                        ImportFailureKind::InvalidInput,
                        error,
                    )
                })?;
            let binding = entry.importer().cloned().ok_or_else(|| {
                source_failure(
                    file_path,
                    &self.target,
                    Some(entry.key()),
                    Some(entry.id()),
                    None,
                    ImportFailurePhase::Analysis,
                    ImportFailureKind::ImporterUnavailable,
                    AssetRegistryError::Import(format!(
                        "importable source '{registry_path}' is missing its importer binding"
                    )),
                )
            })?;
            let settings = binding.settings().clone();
            let request = self
                .analyze_request(entry.id(), &registry_path, file_path, settings)
                .map_err(|error| {
                    source_failure(
                        file_path,
                        &self.target,
                        Some(entry.key()),
                        Some(entry.id()),
                        Some(binding.importer_id()),
                        ImportFailurePhase::Analysis,
                        ImportFailureKind::InvalidAction,
                        error,
                    )
                })?;
            let action = self
                .importer_registry
                .materialize_action(binding.importer_id(), &request, &self.manifest)
                .map_err(|failure| {
                    source_materialization_failure(
                        file_path,
                        &self.target,
                        entry.key(),
                        entry.id(),
                        binding.importer_id(),
                        failure,
                    )
                })?;
            for input in action
                .source_inputs()
                .iter()
                .filter(|input| input.is_claimed())
            {
                let source_path = input.source_key().path_without_scheme();
                let relative = source_path.strip_prefix("assets/").ok_or_else(|| {
                    action_failure(
                        file_path,
                        &self.target,
                        &action,
                        ImportFailurePhase::Analysis,
                        ImportFailureKind::InvalidAction,
                        AssetRegistryError::InvalidAssetKey(input.source_key().to_string()),
                    )
                })?;
                let source = self.asset_dir.join(relative);
                if source.as_path() != file_path.as_path() {
                    claimed.insert(source);
                }
            }
        }
        Ok(claimed)
    }

    fn has_importer_for_path(&self, path: &Path) -> bool {
        self.importer_registry.has_importer_for_file(path)
    }

    fn import_stage(&self, path: &Path) -> acacia_asset::ImportStage {
        self.importer_registry
            .catalog_entry_for_source(path)
            .expect("discovery retained only sources with a catalog owner")
            .metadata()
            .stage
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
