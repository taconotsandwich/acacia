use acacia_asset::{AssetRegistryError, ImportAnalyzeRequest, ImportValidateSettingsRequest};
use acacia_core::AssetId;

use super::paths::source_path_from_registry_path;
use super::ImportPipeline;
use super::{compose_importer_fingerprint_salt, compute_input_fingerprint};

impl ImportPipeline {
    pub fn stale_assets(&self) -> Result<Vec<AssetId>, AssetRegistryError> {
        let mut stale = Vec::new();

        for entry in self.registry.all_entries() {
            if entry.path().contains('#') {
                continue;
            }
            let Some(source_path) = source_path_from_registry_path(entry.path()) else {
                continue;
            };
            let full_path = self.asset_dir.join(source_path);
            self.importer_registry.validate_registry_entry(entry)?;
            let Some(binding) = entry.importer() else {
                continue;
            };
            let metadata = self
                .importer_registry
                .catalog_entry_by_id(binding.importer_id())
                .map_err(|error| AssetRegistryError::Import(error.to_string()))?
                .metadata()
                .clone();
            let importer = self
                .importer_registry
                .resolve_by_id(binding.importer_id())
                .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
            importer.validate_settings(&ImportValidateSettingsRequest {
                settings: binding.settings().clone(),
            })?;
            let analysis = importer.analyze(&ImportAnalyzeRequest {
                source_path: full_path.to_string_lossy().to_string(),
                asset_dir: self.asset_dir.to_string_lossy().to_string(),
                settings: binding.settings().clone(),
                target: self.target.clone(),
            })?;
            let identity_salt = compose_importer_fingerprint_salt(
                &metadata,
                binding.settings(),
                analysis.identity_salt(),
            );
            let fingerprint = compute_input_fingerprint(
                &full_path,
                analysis.fingerprint_inputs(),
                &identity_salt,
                &self.target,
            )?;
            let record = self
                .manifest
                .get_for_profile(entry.path(), &self.target.cache_key());
            let record_valid = match record {
                Some(record) => {
                    self.primary_output_matches(record, entry.id())
                        && self.dependency_snapshots_match(record)
                        && self.recorded_outputs_are_valid(record)?
                }
                None => false,
            };
            let needs_reimport = self.manifest.needs_reimport(
                entry.path(),
                &self.target.cache_key(),
                &metadata.id,
                &metadata.algorithm_version,
                &fingerprint,
            ) || !record_valid;
            if needs_reimport {
                stale.push(entry.id());
            }
        }

        Ok(stale)
    }
}
