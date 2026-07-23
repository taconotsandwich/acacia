use acacia_asset::AssetRegistryError;
use acacia_core::AssetId;

use super::paths::source_path_from_registry_path;
use super::ImportPipeline;
use super::{compose_importer_fingerprint_salt, compute_input_fingerprint};

impl ImportPipeline {
    pub fn stale_assets(&self) -> Result<Vec<AssetId>, AssetRegistryError> {
        let mut stale = Vec::new();

        for entry in self.registry.all_entries() {
            if entry.path.contains('#') {
                continue;
            }
            let Some(source_path) = source_path_from_registry_path(&entry.path) else {
                continue;
            };
            let full_path = self.asset_dir.join(source_path);
            let Ok(importer) = self.importer_registry.resolve(&full_path) else {
                continue;
            };
            let metadata = importer.metadata();
            let schema = importer.settings_schema();
            let settings = schema.defaults();
            schema.validate(&settings).map_err(|error| {
                AssetRegistryError::Import(format!(
                    "importer '{}' has invalid default settings: {error}",
                    metadata.id
                ))
            })?;
            let analysis = importer.analyze(&full_path, &self.asset_dir, &settings)?;
            let source_salt = importer.fingerprint_salt(&full_path)?;
            let identity_salt = compose_importer_fingerprint_salt(&metadata, &source_salt);
            let fingerprint = compute_input_fingerprint(
                &full_path,
                &analysis.fingerprint_inputs,
                &identity_salt,
                &self.target,
            )?;
            let record = self
                .manifest
                .get_for_profile(&entry.path, &self.target.cache_key());
            let record_valid = match record {
                Some(record) => {
                    self.primary_output_matches(record, entry.id)
                        && self.dependency_snapshots_match(record)
                        && self.recorded_outputs_are_valid(record)?
                }
                None => false,
            };
            let needs_reimport = self.manifest.needs_reimport(
                &entry.path,
                &self.target.cache_key(),
                &metadata.id,
                &metadata.algorithm_version,
                &fingerprint,
            ) || !record_valid;
            if needs_reimport {
                stale.push(entry.id);
            }
        }

        Ok(stale)
    }
}
