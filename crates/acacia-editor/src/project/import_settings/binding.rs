use acacia_asset::{
    error::AssetRegistryError, ImporterCatalog, ImporterCatalogEntry, ImporterSettings,
    ImporterSettingsSchema, RegistryEntry,
};

pub(in crate::project) struct ResolvedImporterBinding<'a> {
    pub(in crate::project) importer_id: &'a str,
    pub(in crate::project) catalog_entry: &'a ImporterCatalogEntry,
    pub(in crate::project) schema: &'a ImporterSettingsSchema,
    pub(in crate::project) settings: &'a ImporterSettings,
}

pub(super) struct ResolvedImportSettings<'a> {
    pub(super) importer_id: &'a str,
    pub(super) schema: &'a ImporterSettingsSchema,
    pub(super) settings: &'a ImporterSettings,
}

impl<'a> ResolvedImporterBinding<'a> {
    pub(super) fn import_settings(&self) -> ResolvedImportSettings<'a> {
        ResolvedImportSettings {
            importer_id: self.importer_id,
            schema: self.schema,
            settings: self.settings,
        }
    }
}

pub(in crate::project) fn resolve_binding<'a>(
    catalog: &'a ImporterCatalog,
    entry: &'a RegistryEntry,
) -> Result<Option<ResolvedImporterBinding<'a>>, AssetRegistryError> {
    catalog.validate_registry_entry(entry)?;
    let Some(binding) = entry.importer() else {
        return Ok(None);
    };

    let catalog_entry = catalog
        .importers()
        .iter()
        .find(|candidate| candidate.metadata().id == binding.importer_id())
        .ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "asset '{}' binds importer '{}', which is absent from the project catalog",
                entry.path(),
                binding.importer_id()
            ))
        })?;

    Ok(Some(ResolvedImporterBinding {
        importer_id: binding.importer_id(),
        catalog_entry,
        schema: catalog_entry.settings_schema(),
        settings: binding.settings(),
    }))
}

#[cfg(test)]
mod tests {
    use acacia_asset::{
        AssetRegistry, ImportStage, ImporterCatalog, ImporterCatalogEntry, ImporterDeclaration,
        ImporterImplementation, ImporterMetadata, ImporterSettingsSchema,
    };

    use super::resolve_binding;

    fn catalog() -> ImporterCatalog {
        let declaration = ImporterDeclaration::new(
            ImporterMetadata::new(
                "image",
                "test-image",
                "acacia-test",
                ["png"],
                ImportStage::Source,
            ),
            ImporterSettingsSchema::empty(),
        )
        .unwrap();
        let entry = ImporterCatalogEntry::new(
            declaration,
            ImporterImplementation::BuiltIn,
            "acacia-test-engine",
        )
        .unwrap();
        ImporterCatalog::new(vec![entry]).unwrap()
    }

    #[test]
    fn authored_and_generated_assets_without_bindings_have_no_import_settings() {
        let catalog = catalog();
        let mut registry = AssetRegistry::new();
        let authored_id = registry
            .register_authored_source("assets/materials/paint.acaciadata", "Material")
            .unwrap();
        assert!(
            resolve_binding(&catalog, registry.lookup(authored_id).unwrap())
                .unwrap()
                .is_none()
        );

        let imported_id = catalog
            .register_imported_source(&mut registry, "assets/textures/hero.png", "Texture2D")
            .unwrap();
        let generated_id = registry
            .register_generated_subasset(imported_id, "sprite", "acacia.render2d.sprite")
            .unwrap();
        assert!(
            resolve_binding(&catalog, registry.lookup(generated_id).unwrap())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn importable_primary_missing_its_catalog_binding_is_rejected() {
        let catalog = catalog();
        let mut registry = AssetRegistry::new();
        let id = registry
            .register_authored_source("assets/textures/hero.png", "Texture2D")
            .unwrap();

        assert!(resolve_binding(&catalog, registry.lookup(id).unwrap()).is_err());
    }
}
