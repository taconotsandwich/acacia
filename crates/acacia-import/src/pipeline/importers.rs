use std::path::Path;

use acacia_asset::AssetRegistryError;

use super::ImportPipeline;

impl ImportPipeline {
    pub(super) fn select_importer(
        &self,
        path: &Path,
        ext: &str,
        importer_id: Option<&str>,
    ) -> Result<usize, AssetRegistryError> {
        if let Some(importer_id) = importer_id {
            let Some(index) = self
                .importers
                .iter()
                .position(|importer| importer.id() == importer_id)
            else {
                return Err(AssetRegistryError::Import(format!(
                    "importer '{importer_id}' is not registered"
                )));
            };
            if !self.importers[index].extensions().contains(&ext) {
                return Err(AssetRegistryError::Import(format!(
                    "importer '{}' does not support extension '{}' (path: {})",
                    importer_id,
                    ext,
                    path.display()
                )));
            }
            return Ok(index);
        }

        self.importers
            .iter()
            .position(|imp| imp.extensions().contains(&ext))
            .ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "no importer for extension '{}' (path: {})",
                    ext,
                    path.display()
                ))
            })
    }
}
