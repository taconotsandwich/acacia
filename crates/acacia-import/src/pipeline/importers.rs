use std::path::Path;

use acacia_asset::{AssetRegistryError, ImporterBinding, ImporterSettings};
use acacia_core::AssetId;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::failure::source_failure;
use super::ImportPipeline;

impl ImportPipeline {
    pub fn configure_importer_settings(
        &mut self,
        path: &Path,
        settings: ImporterSettings,
    ) -> Result<AssetId, ImportFailure> {
        self.load_state()?;
        let before_registry = self.registry.clone();
        let result: Result<AssetId, AssetRegistryError> = (|| {
            let path = self.canonical_import_source(path)?;
            let registry_path = self.registry_asset_path(&path)?;
            self.register_imported_source(&path, &registry_path)?;
            let id = self
                .registry
                .lookup_by_path(&registry_path)
                .expect("configured source was registered")
                .id();
            self.importer_registry
                .replace_importer_settings(&mut self.registry, id, settings)?;
            Ok(id)
        })();
        if result.is_err() {
            self.registry = before_registry;
        }
        result.map_err(|error| {
            let kind = match &error {
                AssetRegistryError::Io(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    ImportFailureKind::SourceNotFound
                }
                AssetRegistryError::Io(_) => ImportFailureKind::Io,
                _ => ImportFailureKind::InvalidInput,
            };
            source_failure(
                path,
                &self.target,
                None,
                None,
                None,
                ImportFailurePhase::Preparation,
                kind,
                error,
            )
        })
    }

    pub(super) fn register_imported_source(
        &mut self,
        _path: &Path,
        registry_path: &str,
    ) -> Result<ImporterBinding, AssetRegistryError> {
        let type_name = self
            .registry
            .lookup_by_path(registry_path)
            .map(|entry| entry.type_name().to_owned())
            .unwrap_or_else(|| acacia_asset::asset_type_for_path(registry_path).to_owned());
        self.importer_registry.register_imported_source(
            &mut self.registry,
            registry_path,
            type_name,
        )?;
        let entry = self
            .registry
            .lookup_by_path(registry_path)
            .expect("the imported source was registered");
        self.importer_registry.validate_registry_entry(entry)?;
        entry.importer().cloned().ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "importable source '{registry_path}' is missing its importer binding"
            ))
        })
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
