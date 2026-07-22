use std::path::Path;

use acacia_asset::AssetRegistryError;

use super::ImportPipeline;

impl ImportPipeline {
    pub(super) fn select_importer(
        &self,
        path: &Path,
        importer_id: Option<&str>,
    ) -> Result<String, AssetRegistryError> {
        if let Some(importer_id) = importer_id {
            let explicit = self
                .importer_registry
                .resolve_by_id(importer_id)
                .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
            let owner = self
                .importer_registry
                .resolve(path)
                .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
            if explicit.metadata().id != owner.metadata().id {
                return Err(AssetRegistryError::Import(format!(
                    "importer '{}' does not own source '{}' (owned by '{}')",
                    importer_id,
                    path.display(),
                    owner.metadata().id
                )));
            }
            return Ok(importer_id.to_string());
        }

        self.importer_registry
            .resolve(path)
            .map(|importer| importer.metadata().id.to_string())
            .map_err(|error| AssetRegistryError::Import(error.to_string()))
    }

    pub(super) fn importer_by_id(
        &self,
        importer_id: &str,
    ) -> Result<&dyn acacia_asset::Importer, AssetRegistryError> {
        self.importer_registry
            .resolve_by_id(importer_id)
            .map_err(|error| AssetRegistryError::Import(error.to_string()))
    }
}
