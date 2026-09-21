use acacia_core::AssetId;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::failure::{source_failure, FailingSource};
use super::paths::source_path_from_registry_path;
use super::ImportPipeline;

impl ImportPipeline {
    pub(crate) fn stale_assets(&self) -> Result<Vec<AssetId>, ImportFailure> {
        let mut stale = Vec::new();

        for entry in self.registry.all_entries() {
            if entry.path().contains('#') {
                continue;
            }
            let Some(source_path) = source_path_from_registry_path(entry.path()) else {
                continue;
            };
            let full_path = self.asset_dir.join(source_path);
            if self.registry_validation_mode == super::RegistryValidationMode::TolerateUnbound
                && entry.importer().is_some_and(|binding| {
                    !self
                        .importer_registry
                        .catalog()
                        .importers()
                        .iter()
                        .any(|importer| importer.metadata().id == binding.importer_id())
                })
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
                        ImportFailureKind::Io,
                        error.into(),
                    ));
                }
            }
            self.importer_registry
                .validate_registry_entry(entry)
                .map_err(|error| {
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
            let request = self
                .analyze_request(
                    entry.id(),
                    entry.path(),
                    &full_path,
                    binding.settings().clone(),
                )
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
            let evaluation = self.importer_registry.evaluate_action(
                binding.importer_id(),
                &request,
                &self.manifest,
                |record| self.recorded_outputs_are_valid(record),
            )?;
            if !evaluation.is_current() {
                stale.push(entry.id());
            }
        }

        Ok(stale)
    }
}
