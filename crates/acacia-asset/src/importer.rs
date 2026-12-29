use alloc::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::AssetKey;
use crate::error::AssetRegistryError;
use crate::import_action::{
    ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult, ImportValidateSettingsRequest,
    ImporterImplementation,
};
use crate::importer_settings::{
    ImporterSettings, ImporterSettingsError, ImporterSettingsSchema, ReconciledImporterSettings,
};
use crate::registry::{AssetRegistry, RegistryEntry};

#[path = "importer_source_scope.rs"]
mod source_scope;
#[path = "importer_validation.rs"]
mod validation;
pub(crate) use validation::is_canonical_importer_token;
use validation::validate_importer_metadata;
pub use validation::{ImporterCatalogError, normalize_importer_extension, validate_engine_identity};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImporterMetadata {
    pub id: String,
    pub algorithm_version: String,
    pub package: String,
    pub extensions: Vec<String>,
}

impl ImporterMetadata {
    pub fn new<I, E>(
        id: impl Into<String>,
        algorithm_version: impl Into<String>,
        package: impl Into<String>,
        extensions: I,
    ) -> Self
    where
        I: IntoIterator<Item = E>,
        E: AsRef<str>,
    {
        Self {
            id: id.into(),
            algorithm_version: algorithm_version.into(),
            package: package.into(),
            extensions: extensions
                .into_iter()
                .map(|extension| extension.as_ref().to_owned())
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "ImporterDeclarationFields", into = "ImporterDeclarationFields")]
pub struct ImporterDeclaration {
    metadata: ImporterMetadata,
    settings_schema: ImporterSettingsSchema,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImporterDeclarationFields {
    metadata: ImporterMetadata,
    settings_schema: ImporterSettingsSchema,
}

impl ImporterDeclaration {
    pub fn new(
        mut metadata: ImporterMetadata,
        settings_schema: ImporterSettingsSchema,
    ) -> Result<Self, ImporterCatalogError> {
        validate_importer_metadata(&mut metadata)?;
        settings_schema
            .validate(&settings_schema.defaults())
            .map_err(|source| ImporterCatalogError::InvalidSettingsDefaults {
                id: metadata.id.clone(),
                source,
            })?;
        Ok(Self {
            metadata,
            settings_schema,
        })
    }

    pub fn from_importer(importer: &dyn Importer) -> Result<Self, ImporterCatalogError> {
        Self::new(importer.metadata(), importer.settings_schema())
    }

    pub fn metadata(&self) -> &ImporterMetadata {
        &self.metadata
    }

    pub fn settings_schema(&self) -> &ImporterSettingsSchema {
        &self.settings_schema
    }
}

impl TryFrom<ImporterDeclarationFields> for ImporterDeclaration {
    type Error = ImporterCatalogError;

    fn try_from(fields: ImporterDeclarationFields) -> Result<Self, Self::Error> {
        Self::new(fields.metadata, fields.settings_schema)
    }
}

impl From<ImporterDeclaration> for ImporterDeclarationFields {
    fn from(declaration: ImporterDeclaration) -> Self {
        Self {
            metadata: declaration.metadata,
            settings_schema: declaration.settings_schema,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "ImporterCatalogEntryFields", into = "ImporterCatalogEntryFields")]
pub struct ImporterCatalogEntry {
    declaration: ImporterDeclaration,
    implementation: ImporterImplementation,
    engine_identity: String,
    editor_only_extensions: Vec<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImporterCatalogEntryFields {
    declaration: ImporterDeclaration,
    implementation: ImporterImplementation,
    engine_identity: String,
    editor_only_extensions: Vec<String>,
}

impl ImporterCatalogEntry {
    pub fn new(
        declaration: ImporterDeclaration,
        implementation: ImporterImplementation,
        engine_identity: impl Into<String>,
    ) -> Result<Self, ImporterCatalogError> {
        let engine_identity = engine_identity.into();
        validate_engine_identity(&engine_identity)?;
        Ok(Self {
            declaration,
            implementation,
            engine_identity,
            editor_only_extensions: Vec::new(),
        })
    }

    pub fn from_importer(
        importer: &dyn Importer,
        implementation: ImporterImplementation,
        engine_identity: impl Into<String>,
    ) -> Result<Self, ImporterCatalogError> {
        Self::new(
            ImporterDeclaration::from_importer(importer)?,
            implementation,
            engine_identity,
        )
    }

    pub fn declaration(&self) -> &ImporterDeclaration {
        &self.declaration
    }

    pub fn metadata(&self) -> &ImporterMetadata {
        self.declaration.metadata()
    }

    pub fn settings_schema(&self) -> &ImporterSettingsSchema {
        self.declaration.settings_schema()
    }

    pub fn implementation(&self) -> &ImporterImplementation {
        &self.implementation
    }

    pub fn engine_identity(&self) -> &str {
        &self.engine_identity
    }

    pub fn is_managed(&self) -> bool {
        matches!(self.implementation, ImporterImplementation::Managed { .. })
    }

    /// Reconciles stored settings against this importer's schema.
    ///
    /// Managed importers fill missing fields from defaults and drop stored
    /// fields that were removed or changed type; built-in importers stay
    /// strict and only materialize declared optional defaults.
    pub fn reconcile_settings(
        &self,
        settings: &ImporterSettings,
    ) -> Result<ReconciledImporterSettings, ImporterSettingsError> {
        if self.is_managed() {
            Ok(self.settings_schema().reconcile_managed_settings(settings))
        } else {
            self.settings_schema()
                .materialize_optional_defaults(settings)
                .map(|settings| ReconciledImporterSettings {
                    settings,
                    dropped: Vec::new(),
                })
        }
    }
}

impl TryFrom<ImporterCatalogEntryFields> for ImporterCatalogEntry {
    type Error = ImporterCatalogError;

    fn try_from(fields: ImporterCatalogEntryFields) -> Result<Self, Self::Error> {
        Self::new(fields.declaration, fields.implementation, fields.engine_identity)?
            .with_editor_only_extensions(fields.editor_only_extensions)
    }
}

impl From<ImporterCatalogEntry> for ImporterCatalogEntryFields {
    fn from(entry: ImporterCatalogEntry) -> Self {
        Self {
            declaration: entry.declaration,
            implementation: entry.implementation,
            engine_identity: entry.engine_identity,
            editor_only_extensions: entry.editor_only_extensions,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "ImporterCatalogFields", into = "ImporterCatalogFields")]
pub struct ImporterCatalog {
    importers: Vec<ImporterCatalogEntry>,
    script_crates: Vec<AssetKey>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImporterCatalogFields {
    importers: Vec<ImporterCatalogEntry>,
    script_crates: Vec<AssetKey>,
}

impl ImporterCatalog {
    pub fn new(mut importers: Vec<ImporterCatalogEntry>) -> Result<Self, ImporterCatalogError> {
        let mut importer_ids = BTreeSet::new();
        let mut extension_owners = BTreeMap::<String, String>::new();
        for entry in &importers {
            validate_engine_identity(&entry.engine_identity)?;
            let id = entry.metadata().id.clone();
            if !importer_ids.insert(id.clone()) {
                return Err(ImporterCatalogError::DuplicateImporterId { id });
            }
            for extension in &entry.metadata().extensions {
                if let Some(owner_id) = extension_owners.insert(extension.clone(), id.clone()) {
                    return Err(ImporterCatalogError::DuplicateExtensionOwner {
                        extension: extension.clone(),
                        owner_id,
                        contender_id: id,
                    });
                }
            }
        }
        importers.sort_by(|left, right| left.metadata().id.cmp(&right.metadata().id));
        Ok(Self {
            importers,
            script_crates: Vec::new(),
        })
    }

    pub fn empty() -> Self {
        Self {
            importers: Vec::new(),
            script_crates: Vec::new(),
        }
    }

    pub fn importers(&self) -> &[ImporterCatalogEntry] {
        &self.importers
    }

    pub fn into_importers(self) -> Vec<ImporterCatalogEntry> {
        self.importers
    }

    pub fn validate(&self) -> Result<(), ImporterCatalogError> {
        Self::new(self.importers.clone()).map(|_| ())
    }

    pub fn validate_registry(&self, registry: &AssetRegistry) -> Result<(), AssetRegistryError> {
        self.validate_registry_entries(registry.all_entries(), false)
            .map(|_| ())
    }

    pub fn validate_registry_for_target(
        &self,
        registry: &AssetRegistry,
        target: &crate::ImportTarget,
        tolerate_unbound: bool,
    ) -> Result<Vec<String>, AssetRegistryError> {
        self.validate_registry_entries(
            registry
                .all_entries()
                .iter()
                .filter(|entry| target.role() == crate::ImportRole::Editor || !entry.key().is_editor_only()),
            tolerate_unbound,
        )
    }

    fn validate_registry_entries<'entry>(
        &self,
        entries: impl IntoIterator<Item = &'entry RegistryEntry>,
        tolerate_unbound: bool,
    ) -> Result<Vec<String>, AssetRegistryError> {
        let mut skipped = Vec::new();
        for entry in entries {
            if self.validate_registry_entry_for_mode(entry, tolerate_unbound)? {
                skipped.push(entry.path.clone());
            }
        }
        Ok(skipped)
    }

    pub fn materialize_registry_defaults(&self, registry: &mut AssetRegistry) -> Result<usize, AssetRegistryError> {
        self.materialize_registry_defaults_reporting(registry)
            .map(|(count, _)| count)
    }

    pub fn materialize_registry_defaults_reporting(
        &self,
        registry: &mut AssetRegistry,
    ) -> Result<(usize, Vec<DroppedAssetImporterSetting>), AssetRegistryError> {
        let mut updates = Vec::new();
        let mut dropped = Vec::new();
        for entry in registry.all_entries() {
            if entry.key.scheme() != "project" || entry.key.fragment().is_some() {
                continue;
            }
            let Some(binding) = entry.importer.as_ref() else {
                continue;
            };
            let Some(owner) = self.entry_for_source(Path::new(&entry.path)) else {
                continue;
            };
            if owner.metadata().id != binding.importer_id() {
                continue;
            }
            let reconciled = owner.reconcile_settings(binding.settings()).map_err(|error| {
                AssetRegistryError::Import(format!(
                    "asset '{}' has invalid settings for importer '{}': {error}",
                    entry.path,
                    binding.importer_id()
                ))
            })?;
            for item in reconciled.dropped {
                dropped.push(DroppedAssetImporterSetting {
                    asset_path: entry.path.clone(),
                    importer_id: binding.importer_id().to_owned(),
                    field: item.field,
                    reason: item.reason,
                });
            }
            if &reconciled.settings != binding.settings() {
                updates.push((entry.id(), binding.importer_id().to_owned(), reconciled.settings));
            }
        }
        let count = updates.len();
        for (id, importer_id, settings) in updates {
            registry.replace_validated_importer_settings(id, &importer_id, settings)?;
        }
        Ok((count, dropped))
    }

    pub fn validate_registry_tolerating_unbound(
        &self,
        registry: &AssetRegistry,
    ) -> Result<Vec<String>, AssetRegistryError> {
        self.validate_registry_entries(registry.all_entries(), true)
    }

    pub fn is_registry_entry_unbound(&self, entry: &RegistryEntry) -> Result<bool, AssetRegistryError> {
        self.classify_registry_entry(entry)
            .map(|classification| classification == RegistryEntryValidation::UnboundImporter)
    }

    pub fn validate_registry_entry(&self, entry: &RegistryEntry) -> Result<(), AssetRegistryError> {
        self.validate_registry_entry_for_mode(entry, false).map(|_| ())
    }

    fn validate_registry_entry_for_mode(
        &self,
        entry: &RegistryEntry,
        tolerate_unbound: bool,
    ) -> Result<bool, AssetRegistryError> {
        match self.classify_registry_entry(entry)? {
            RegistryEntryValidation::Valid => Ok(false),
            RegistryEntryValidation::UnboundImporter if tolerate_unbound => Ok(true),
            RegistryEntryValidation::UnboundImporter => {
                let binding = entry
                    .importer
                    .as_ref()
                    .expect("unbound importer classification requires a binding");
                Err(AssetRegistryError::Import(format!(
                    "asset '{}' binds importer '{}', but its source is not importable",
                    entry.path,
                    binding.importer_id()
                )))
            }
        }
    }

    fn classify_registry_entry(&self, entry: &RegistryEntry) -> Result<RegistryEntryValidation, AssetRegistryError> {
        if entry.key.scheme() != "project" || entry.key.fragment().is_some() {
            if entry.importer.is_some() {
                return Err(AssetRegistryError::Import(format!(
                    "asset '{}' cannot carry an importer binding",
                    entry.path
                )));
            }
            return Ok(RegistryEntryValidation::Valid);
        }

        let path = Path::new(&entry.path);
        let owner = self.entry_for_source_extension(path);
        match (&entry.importer, owner) {
            (Some(binding), Some(owner)) => {
                if !self.claims_source(owner, path) {
                    return Ok(RegistryEntryValidation::UnboundImporter);
                }
                let metadata = owner.metadata();
                if metadata.id != binding.importer_id() {
                    return Err(AssetRegistryError::Import(format!(
                        "asset '{}' binds importer '{}', but extension ownership belongs to '{}'",
                        entry.path,
                        binding.importer_id(),
                        metadata.id
                    )));
                }
                owner.reconcile_settings(binding.settings()).map_err(|error| {
                    AssetRegistryError::Import(format!(
                        "asset '{}' has invalid settings for importer '{}': {error}",
                        entry.path,
                        binding.importer_id()
                    ))
                })?;
                Ok(RegistryEntryValidation::Valid)
            }
            (Some(_), None) => Ok(RegistryEntryValidation::UnboundImporter),
            (None, Some(owner)) if self.claims_source(owner, path) => Err(AssetRegistryError::Import(format!(
                "importable source '{}' is missing its '{}' importer binding",
                entry.path,
                owner.metadata().id
            ))),
            (None, _) => Ok(RegistryEntryValidation::Valid),
        }
    }

    pub fn replace_registry_importer_settings(
        &self,
        registry: &mut AssetRegistry,
        id: AssetId,
        settings: ImporterSettings,
    ) -> Result<(), AssetRegistryError> {
        let entry = registry
            .lookup(id)
            .ok_or_else(|| AssetRegistryError::NotFound(id.to_string()))?;
        self.validate_registry_entry(entry)?;
        let importer_id = entry
            .importer
            .as_ref()
            .ok_or_else(|| AssetRegistryError::Import(format!("asset '{}' is not owned by an importer", entry.path)))?
            .importer_id()
            .to_owned();
        let owner = self
            .importers
            .iter()
            .find(|entry| entry.metadata().id == importer_id)
            .expect("validated importer binding must resolve through this catalog");
        let settings = owner.settings_schema().materialize_optional_defaults(&settings)?;
        registry.replace_validated_importer_settings(id, &importer_id, settings)
    }

    pub fn register_imported_source(
        &self,
        registry: &mut AssetRegistry,
        path: &str,
        type_name: impl Into<String>,
    ) -> Result<AssetId, AssetRegistryError> {
        let owner = self
            .entry_for_source(Path::new(path))
            .ok_or_else(|| AssetRegistryError::Import(format!("source '{path}' has no importer catalog owner")))?;
        let binding = crate::ImporterBinding::new(owner.metadata().id.clone(), owner.settings_schema().defaults())?;
        registry.register_imported_source(path, type_name, binding)
    }

    pub fn default_binding_for_source(&self, path: &Path) -> Result<crate::ImporterBinding, AssetRegistryError> {
        let owner = self.entry_for_source(path).ok_or_else(|| {
            AssetRegistryError::Import(format!("source '{}' has no importer catalog owner", path.display()))
        })?;
        crate::ImporterBinding::new(owner.metadata().id.clone(), owner.settings_schema().defaults())
    }

    pub fn configure_imported_source(
        &self,
        registry: &mut AssetRegistry,
        path: &str,
        type_name: impl Into<String>,
        settings: ImporterSettings,
    ) -> Result<AssetId, AssetRegistryError> {
        let id = self.register_imported_source(registry, path, type_name)?;
        self.replace_registry_importer_settings(registry, id, settings)?;
        Ok(id)
    }

    pub fn entry_for_source(&self, path: &Path) -> Option<&ImporterCatalogEntry> {
        self.entry_for_source_extension(path)
            .filter(|entry| self.claims_source(entry, path))
    }

    fn entry_for_source_extension(&self, path: &Path) -> Option<&ImporterCatalogEntry> {
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .and_then(normalize_importer_extension)?;
        self.importers
            .iter()
            .find(|entry| entry.metadata().extensions.contains(&extension))
    }
}

/// One stored setting field dropped while reconciling a project asset's
/// managed importer settings against the importer's current schema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DroppedAssetImporterSetting {
    pub asset_path: String,
    pub importer_id: String,
    pub field: String,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RegistryEntryValidation {
    Valid,
    UnboundImporter,
}

impl TryFrom<ImporterCatalogFields> for ImporterCatalog {
    type Error = ImporterCatalogError;

    fn try_from(fields: ImporterCatalogFields) -> Result<Self, Self::Error> {
        Self::new(fields.importers)?.with_script_crates(fields.script_crates)
    }
}

impl From<ImporterCatalog> for ImporterCatalogFields {
    fn from(catalog: ImporterCatalog) -> Self {
        Self {
            importers: catalog.importers,
            script_crates: catalog.script_crates,
        }
    }
}

#[path = "importer_progress.rs"]
mod progress;
pub use progress::{ImportProgressSink, ImportProgressUpdate, ImportProgressUpdateError};

pub trait Importer: Send + Sync + 'static {
    fn metadata(&self) -> ImporterMetadata;

    fn settings_schema(&self) -> ImporterSettingsSchema;

    fn validate_settings(&self, request: &ImportValidateSettingsRequest) -> Result<(), AssetRegistryError> {
        self.settings_schema().validate(&request.settings)?;
        Ok(())
    }

    fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError>;

    /// Executes one import action.
    ///
    /// An importer whose work can last longer than a moment must check
    /// [`ImportProgressSink::is_cancelled`] while it runs. Returning an error
    /// after observing cancellation is correct: the coordinator treats the
    /// cancelled batch as the result and does not report that importer error.
    fn execute(
        &self,
        request: &ImportExecuteRequest,
        progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError>;
}

#[cfg(test)]
#[path = "tests/importer/mod.rs"]
mod tests;
