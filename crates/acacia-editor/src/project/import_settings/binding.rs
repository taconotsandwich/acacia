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
#[path = "../../tests/project/import_settings/binding/mod.rs"]
mod tests;
