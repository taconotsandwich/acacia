use acacia_asset::AssetRegistryError;
use acacia_core::AssetId;

use super::paths::source_path_from_registry_path;
use super::ImportPipeline;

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
            let request = self.analyze_request(
                entry.id(),
                entry.path(),
                &full_path,
                binding.settings().clone(),
            )?;
            let action = self.importer_registry.materialize_action(
                binding.importer_id(),
                &request,
                &self.manifest,
            )?;
            let record = self.manifest.get(action.primary().source_key());
            let record_valid = match record {
                Some(record) => {
                    record.action == action
                        && self.primary_output_matches(record, entry.id())
                        && self.recorded_outputs_are_valid(record)?
                }
                None => false,
            };
            if !record_valid {
                stale.push(entry.id());
            }
        }

        Ok(stale)
    }
}
