use acacia_core::AssetId;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::ImportPipeline;
use super::failure::{FailingSource, source_failure};
use super::paths::source_path_from_registry_path;

impl ImportPipeline {
    pub(crate) fn stale_assets(&self) -> Result<Vec<AssetId>, ImportFailure> {
        let ignore = self.load_project_ignore()?;
        self.stale_assets_with_ignore(&ignore)
    }

    fn stale_assets_with_ignore(
        &self,
        ignore: &acacia_project::ignore::ProjectIgnore,
    ) -> Result<Vec<AssetId>, ImportFailure> {
        let mut stale = Vec::new();
        let asset_ids_by_key = self.asset_ids_by_key();

        for entry in self.registry.all_entries() {
            if self.target.role() != acacia_asset::ImportRole::Editor && entry.key().is_editor_only() {
                continue;
            }
            if entry.path().contains('#') {
                continue;
            }
            let Some(source_path) = source_path_from_registry_path(entry.path()) else {
                continue;
            };
            let full_path = self.asset_dir.join(source_path);
            if ignore.is_ignored(&full_path, false) {
                continue;
            }
            if self.registry_validation_mode == super::RegistryValidationMode::TolerateUnbound
                && self
                    .importer_registry
                    .catalog()
                    .is_registry_entry_unbound(entry)
                    .unwrap_or(false)
            {
                continue;
            }
            match full_path.symlink_metadata() {
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(source_failure(
                        FailingSource {
                            key: Some(entry.key()),
                            asset_id: Some(entry.id()),
                            importer_id: entry.importer().map(|binding| binding.importer_id()),
                            ..FailingSource::at(&full_path)
                        },
                        &self.target,
                        ImportFailurePhase::Preparation,
                        ImportFailureKind::IO,
                        error.into(),
                    ));
                }
            }
            self.importer_registry.validate_registry_entry(entry).map_err(|error| {
                source_failure(
                    FailingSource {
                        key: Some(entry.key()),
                        asset_id: Some(entry.id()),
                        importer_id: entry.importer().map(|binding| binding.importer_id()),
                        ..FailingSource::at(&full_path)
                    },
                    &self.target,
                    ImportFailurePhase::Preparation,
                    ImportFailureKind::InvalidInput,
                    error,
                )
            })?;
            let Some(binding) = entry.importer() else {
                continue;
            };
            let settings = self
                .importer_registry
                .effective_entry_settings(entry)
                .map_err(|error| {
                    source_failure(
                        FailingSource {
                            key: Some(entry.key()),
                            asset_id: Some(entry.id()),
                            importer_id: Some(binding.importer_id()),
                            ..FailingSource::at(&full_path)
                        },
                        &self.target,
                        ImportFailurePhase::Analysis,
                        ImportFailureKind::InvalidAction,
                        error,
                    )
                })?
                .unwrap_or_else(|| binding.settings().clone());
            let request = self
                .analyze_request(entry.id(), entry.path(), &full_path, settings, &asset_ids_by_key)
                .map_err(|error| {
                    source_failure(
                        FailingSource {
                            key: Some(entry.key()),
                            asset_id: Some(entry.id()),
                            importer_id: Some(binding.importer_id()),
                            ..FailingSource::at(&full_path)
                        },
                        &self.target,
                        ImportFailurePhase::Analysis,
                        ImportFailureKind::InvalidAction,
                        error,
                    )
                })?;
            let evaluation =
                self.importer_registry
                    .evaluate_action(binding.importer_id(), &request, &self.manifest, |record| {
                        self.recorded_outputs_are_valid(record)
                    })?;
            if !evaluation.is_current() {
                stale.push(entry.id());
            }
        }

        Ok(stale)
    }

    /// Whether the project has added, removed, or stale importable sources
    /// relative to the committed registry and this target's manifest.
    pub(crate) fn has_pending_changes(&self) -> Result<bool, ImportFailure> {
        let ignore = self.load_project_ignore()?;
        let has_deleted_imported = self.deleted_sources()?.into_iter().any(|(id, key)| {
            self.registry.lookup(id).is_some_and(|entry| entry.importer().is_some())
                || self.manifest.get(&key).is_some()
        });
        if has_deleted_imported || !self.ignored_manifest_sources(&ignore).is_empty() {
            return Ok(true);
        }
        for file in self.discover_importable_files(&ignore)? {
            let registry_path = self.registry_asset_path(&file).map_err(|error| {
                source_failure(
                    FailingSource::at(&file),
                    &self.target,
                    ImportFailurePhase::Preparation,
                    ImportFailureKind::InvalidInput,
                    error,
                )
            })?;
            if self
                .registry
                .lookup_by_path(&registry_path)
                .is_none_or(|entry| entry.importer().is_none())
            {
                return Ok(true);
            }
        }
        if !self.stale_assets_with_ignore(&ignore)?.is_empty() {
            return Ok(true);
        }
        self.has_pending_stage2_changes()
    }
}
