use std::borrow::Cow;

use acacia_asset::{
    ImporterBinding, ImporterCatalog, ImporterCatalogEntry, ImporterSettings, ImporterSettingsSchema, RegistryEntry,
    error::AssetRegistryError,
};

pub(in crate::project) struct ResolvedImporterBinding<'a> {
    pub(in crate::project) importer_id: &'a str,
    pub(in crate::project) catalog_entry: &'a ImporterCatalogEntry,
    pub(in crate::project) schema: &'a ImporterSettingsSchema,
    pub(in crate::project) settings: Cow<'a, ImporterSettings>,
}

pub(super) struct ResolvedImportSettings<'a> {
    pub(super) importer_id: &'a str,
    pub(super) schema: &'a ImporterSettingsSchema,
    pub(super) settings: &'a ImporterSettings,
}

impl<'a> ResolvedImporterBinding<'a> {
    pub(super) fn import_settings(&self) -> ResolvedImportSettings<'_> {
        ResolvedImportSettings {
            importer_id: self.importer_id,
            schema: self.schema,
            settings: self.settings.as_ref(),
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

    let catalog_entry = catalog_entry_for(catalog, binding.importer_id()).ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "asset '{}' binds importer '{}', which is absent from the project catalog",
            entry.path(),
            binding.importer_id()
        ))
    })?;

    Ok(Some(resolved(binding, catalog_entry)))
}

/// The binding to show for an entry the registry validation has already passed.
///
/// `resolve_binding` answers for a user who is editing a binding: they named
/// that importer, so being told the binding is invalid is the answer they
/// need. Listing an asset asks something weaker -- what can this catalog say
/// about this entry -- and the registry being listed was validated as a whole a
/// moment earlier, under the project's own validation mode. The only entry that
/// can reach here with no catalog importer is therefore one that mode chose to
/// tolerate: an asset whose importer package the project does not enable. It
/// has no binding to show, and it must not take the rest of the asset list
/// down with it.
pub(in crate::project) fn resolve_validated_binding<'a>(
    catalog: &'a ImporterCatalog,
    entry: &'a RegistryEntry,
) -> Option<ResolvedImporterBinding<'a>> {
    let binding = entry.importer()?;
    let catalog_entry = catalog_entry_for(catalog, binding.importer_id())?;
    Some(resolved(binding, catalog_entry))
}

fn catalog_entry_for<'a>(catalog: &'a ImporterCatalog, importer_id: &str) -> Option<&'a ImporterCatalogEntry> {
    catalog
        .importers()
        .iter()
        .find(|candidate| candidate.metadata().id == importer_id)
}

fn resolved<'a>(binding: &'a ImporterBinding, catalog_entry: &'a ImporterCatalogEntry) -> ResolvedImporterBinding<'a> {
    let schema = catalog_entry.settings_schema();
    let settings = if catalog_entry.is_managed() {
        let reconciled = schema.reconcile_managed_settings(binding.settings());
        if reconciled.settings == *binding.settings() {
            Cow::Borrowed(binding.settings())
        } else {
            Cow::Owned(reconciled.settings)
        }
    } else {
        Cow::Borrowed(binding.settings())
    };
    ResolvedImporterBinding {
        importer_id: binding.importer_id(),
        catalog_entry,
        schema,
        settings,
    }
}

#[cfg(test)]
#[path = "../../tests/project/import_settings/binding/mod.rs"]
mod tests;
