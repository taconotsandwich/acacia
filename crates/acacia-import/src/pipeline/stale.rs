use acacia_asset::AssetRegistryError;
use acacia_core::AssetId;

use super::{compute_input_fingerprint, ImportPipeline};

impl ImportPipeline {
    /// Return IDs of assets whose input fingerprint has changed since last
    /// import for the active profile.
    pub fn stale_assets(&self) -> Result<Vec<AssetId>, AssetRegistryError> {
        let mut stale = Vec::new();

        for entry in self.registry.all_entries() {
            let source_path = entry
                .path
                .split_once('#')
                .map(|(path, _)| path)
                .unwrap_or(entry.path.as_str());
            let full_path = self.asset_dir.join(source_path);
            let ext = full_path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let Some(importer) = self
                .importers
                .iter()
                .find(|imp| imp.extensions().contains(&ext))
            else {
                continue;
            };
            let input_files = importer.input_files_for(&full_path, &self.asset_dir);
            let fingerprint_salt = importer.fingerprint_salt(&full_path)?;
            // `compute_input_fingerprint` calls `hash_file` on the primary
            // source. If the source has been deleted, that call returns
            // `NotFound`, which propagates as an I/O error, matching the
            // behavior callers rely on for stale detection.
            let current_fp = compute_input_fingerprint(
                &full_path,
                &input_files,
                &fingerprint_salt,
                &self.active_profile,
            )?;
            if self
                .manifest
                .needs_reimport(entry.id, &self.active_profile.name, &current_fp)
            {
                stale.push(entry.id);
            }
        }

        Ok(stale)
    }
}
