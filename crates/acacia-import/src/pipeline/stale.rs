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
