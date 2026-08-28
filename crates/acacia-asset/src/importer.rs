use alloc::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::error::AssetRegistryError;
use crate::import_action::{
    ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportValidateSettingsRequest, ImporterImplementation,
};
use crate::importer_settings::{ImporterSettings, ImporterSettingsSchema};
use crate::registry::{AssetRegistry, RegistryEntry};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportStage {
    Source,
    Aggregate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImporterMetadata {
    pub id: String,
    pub algorithm_version: String,
    pub package: String,
    pub extensions: Vec<String>,
    pub stage: ImportStage,
}

impl ImporterMetadata {
    pub fn new<I, E>(
        id: impl Into<String>,
        algorithm_version: impl Into<String>,
        package: impl Into<String>,
        extensions: I,
        stage: ImportStage,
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
            stage,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    try_from = "ImporterDeclarationFields",
    into = "ImporterDeclarationFields"
)]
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
#[serde(
    try_from = "ImporterCatalogEntryFields",
    into = "ImporterCatalogEntryFields"
)]
pub struct ImporterCatalogEntry {
    declaration: ImporterDeclaration,
    implementation: ImporterImplementation,
    engine_identity: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImporterCatalogEntryFields {
    declaration: ImporterDeclaration,
    implementation: ImporterImplementation,
    engine_identity: String,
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
}

impl TryFrom<ImporterCatalogEntryFields> for ImporterCatalogEntry {
    type Error = ImporterCatalogError;

    fn try_from(fields: ImporterCatalogEntryFields) -> Result<Self, Self::Error> {
        Self::new(
            fields.declaration,
            fields.implementation,
            fields.engine_identity,
        )
    }
}

impl From<ImporterCatalogEntry> for ImporterCatalogEntryFields {
    fn from(entry: ImporterCatalogEntry) -> Self {
        Self {
            declaration: entry.declaration,
            implementation: entry.implementation,
            engine_identity: entry.engine_identity,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "ImporterCatalogFields", into = "ImporterCatalogFields")]
pub struct ImporterCatalog {
    importers: Vec<ImporterCatalogEntry>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImporterCatalogFields {
    importers: Vec<ImporterCatalogEntry>,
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
        Ok(Self { importers })
    }

    pub fn empty() -> Self {
        Self {
            importers: Vec::new(),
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
        registry
            .all_entries()
            .iter()
            .try_for_each(|entry| self.validate_registry_entry(entry))
    }

    pub fn materialize_registry_defaults(
        &self,
        registry: &mut AssetRegistry,
    ) -> Result<usize, AssetRegistryError> {
        let mut updates = Vec::new();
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
            let settings = owner
                .settings_schema()
                .materialize_optional_defaults(binding.settings())
                .map_err(|error| {
                    AssetRegistryError::Import(format!(
                        "asset '{}' has invalid settings for importer '{}': {error}",
                        entry.path,
                        binding.importer_id()
                    ))
                })?;
            if &settings != binding.settings() {
                updates.push((entry.id(), binding.importer_id().to_owned(), settings));
            }
        }
        let count = updates.len();
        for (id, importer_id, settings) in updates {
            registry.replace_validated_importer_settings(id, &importer_id, settings)?;
        }
        Ok(count)
    }

    pub fn validate_registry_tolerating_unbound(
        &self,
        registry: &AssetRegistry,
    ) -> Result<Vec<String>, AssetRegistryError> {
        let mut skipped = Vec::new();
        for entry in registry.all_entries() {
            if self.classify_registry_entry(entry)? == RegistryEntryValidation::UnboundImporter {
                skipped.push(entry.path.clone());
            }
        }
        Ok(skipped)
    }

    pub fn validate_registry_entry(&self, entry: &RegistryEntry) -> Result<(), AssetRegistryError> {
        match self.classify_registry_entry(entry)? {
            RegistryEntryValidation::Valid => Ok(()),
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

    fn classify_registry_entry(
        &self,
        entry: &RegistryEntry,
    ) -> Result<RegistryEntryValidation, AssetRegistryError> {
        if entry.key.scheme() != "project" || entry.key.fragment().is_some() {
            if entry.importer.is_some() {
                return Err(AssetRegistryError::Import(format!(
                    "asset '{}' cannot carry an importer binding",
                    entry.path
                )));
            }
            return Ok(RegistryEntryValidation::Valid);
        }

        let owner = self.entry_for_source(Path::new(&entry.path));
        match (&entry.importer, owner) {
            (Some(binding), Some(owner)) => {
                let metadata = owner.metadata();
                if metadata.id != binding.importer_id() {
                    return Err(AssetRegistryError::Import(format!(
                        "asset '{}' binds importer '{}', but extension ownership belongs to '{}'",
                        entry.path,
                        binding.importer_id(),
                        metadata.id
                    )));
                }
                owner
                    .settings_schema()
                    .materialize_optional_defaults(binding.settings())
                    .map_err(|error| {
                        AssetRegistryError::Import(format!(
                            "asset '{}' has invalid settings for importer '{}': {error}",
                            entry.path,
                            binding.importer_id()
                        ))
                    })?;
                Ok(RegistryEntryValidation::Valid)
            }
            (Some(_), None) => Ok(RegistryEntryValidation::UnboundImporter),
            (None, Some(owner)) => Err(AssetRegistryError::Import(format!(
                "importable source '{}' is missing its '{}' importer binding",
                entry.path,
                owner.metadata().id
            ))),
            (None, None) => Ok(RegistryEntryValidation::Valid),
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
            .ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "asset '{}' is not owned by an importer",
                    entry.path
                ))
            })?
            .importer_id()
            .to_owned();
        let owner = self
            .importers
            .iter()
            .find(|entry| entry.metadata().id == importer_id)
            .expect("validated importer binding must resolve through this catalog");
        let settings = owner
            .settings_schema()
            .materialize_optional_defaults(&settings)?;
        registry.replace_validated_importer_settings(id, &importer_id, settings)
    }

    pub fn register_imported_source(
        &self,
        registry: &mut AssetRegistry,
        path: &str,
        type_name: impl Into<String>,
    ) -> Result<AssetId, AssetRegistryError> {
        let owner = self.entry_for_source(Path::new(path)).ok_or_else(|| {
            AssetRegistryError::Import(format!("source '{path}' has no importer catalog owner"))
        })?;
        let binding = crate::ImporterBinding::new(
            owner.metadata().id.clone(),
            owner.settings_schema().defaults(),
        )?;
        registry.register_imported_source(path, type_name, binding)
    }

    pub fn default_binding_for_source(
        &self,
        path: &Path,
    ) -> Result<crate::ImporterBinding, AssetRegistryError> {
        let owner = self.entry_for_source(path).ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "source '{}' has no importer catalog owner",
                path.display()
            ))
        })?;
        crate::ImporterBinding::new(
            owner.metadata().id.clone(),
            owner.settings_schema().defaults(),
        )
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

    fn entry_for_source(&self, path: &Path) -> Option<&ImporterCatalogEntry> {
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .and_then(normalize_importer_extension)?;
        self.importers
            .iter()
            .find(|entry| entry.metadata().extensions.contains(&extension))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RegistryEntryValidation {
    Valid,
    UnboundImporter,
}

impl TryFrom<ImporterCatalogFields> for ImporterCatalog {
    type Error = ImporterCatalogError;

    fn try_from(fields: ImporterCatalogFields) -> Result<Self, Self::Error> {
        Self::new(fields.importers)
    }
}

impl From<ImporterCatalog> for ImporterCatalogFields {
    fn from(catalog: ImporterCatalog) -> Self {
        Self {
            importers: catalog.importers,
        }
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ImporterCatalogError {
    #[error("importer id must not be empty")]
    EmptyId,
    #[error("importer id `{id}` is malformed")]
    MalformedId { id: String },
    #[error("importer `{id}` must declare a non-empty algorithm identity")]
    EmptyAlgorithmIdentity { id: String },
    #[error("importer `{id}` must declare a canonical algorithm identity")]
    NonCanonicalAlgorithmIdentity { id: String },
    #[error("importer `{id}` must declare a non-empty package")]
    EmptyPackage { id: String },
    #[error("importer `{id}` declares malformed package `{package}`")]
    MalformedPackage { id: String, package: String },
    #[error("importer `{id}` must declare at least one extension")]
    EmptyExtensions { id: String },
    #[error("importer `{id}` declares malformed extension `{extension}`")]
    MalformedExtension { id: String, extension: String },
    #[error("importer `{id}` declares extension `{extension}` more than once")]
    DuplicateDeclaredExtension { id: String, extension: String },
    #[error("importer id `{id}` is already registered")]
    DuplicateImporterId { id: String },
    #[error(
        "extension `{extension}` is already owned by importer `{owner_id}` and cannot also be owned by `{contender_id}`"
    )]
    DuplicateExtensionOwner {
        extension: String,
        owner_id: String,
        contender_id: String,
    },
    #[error("importer `{id}` has invalid default settings: {source}")]
    InvalidSettingsDefaults {
        id: String,
        source: crate::ImporterSettingsError,
    },
    #[error("importer catalog engine identity must be nonempty and canonical")]
    NonCanonicalEngineIdentity,
}

pub fn validate_engine_identity(engine_identity: &str) -> Result<(), ImporterCatalogError> {
    if engine_identity.is_empty()
        || engine_identity.trim() != engine_identity
        || engine_identity.chars().any(char::is_control)
    {
        return Err(ImporterCatalogError::NonCanonicalEngineIdentity);
    }
    Ok(())
}

fn validate_importer_metadata(metadata: &mut ImporterMetadata) -> Result<(), ImporterCatalogError> {
    let id = metadata.id.clone();
    if id.is_empty() {
        return Err(ImporterCatalogError::EmptyId);
    }
    if !is_canonical_importer_token(&id) {
        return Err(ImporterCatalogError::MalformedId { id });
    }
    if metadata.algorithm_version.is_empty() {
        return Err(ImporterCatalogError::EmptyAlgorithmIdentity { id });
    }
    if metadata.algorithm_version.trim() != metadata.algorithm_version
        || metadata.algorithm_version.chars().any(char::is_control)
    {
        return Err(ImporterCatalogError::NonCanonicalAlgorithmIdentity { id });
    }
    if metadata.package.is_empty() {
        return Err(ImporterCatalogError::EmptyPackage { id });
    }
    if !is_canonical_importer_token(&metadata.package) {
        return Err(ImporterCatalogError::MalformedPackage {
            id,
            package: metadata.package.clone(),
        });
    }
    if metadata.extensions.is_empty() {
        return Err(ImporterCatalogError::EmptyExtensions { id });
    }

    let mut declared = BTreeSet::new();
    let mut extensions = Vec::with_capacity(metadata.extensions.len());
    for extension in &metadata.extensions {
        let normalized = normalize_importer_extension(extension).ok_or_else(|| {
            ImporterCatalogError::MalformedExtension {
                id: id.clone(),
                extension: extension.clone(),
            }
        })?;
        if !declared.insert(normalized.clone()) {
            return Err(ImporterCatalogError::DuplicateDeclaredExtension {
                id,
                extension: normalized,
            });
        }
        extensions.push(normalized);
    }
    extensions.sort();
    metadata.extensions = extensions;
    Ok(())
}

pub(crate) fn is_canonical_importer_token(value: &str) -> bool {
    value.is_ascii()
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
}

pub fn normalize_importer_extension(extension: &str) -> Option<String> {
    if extension.is_empty()
        || !extension.is_ascii()
        || !extension
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return None;
    }
    Some(extension.to_ascii_lowercase())
}

#[path = "importer_progress.rs"]
mod progress;
pub use progress::{ImportProgressSink, ImportProgressUpdate, ImportProgressUpdateError};

pub trait Importer: Send + Sync + 'static {
    fn metadata(&self) -> ImporterMetadata;

    fn settings_schema(&self) -> ImporterSettingsSchema;

    fn validate_settings(
        &self,
        request: &ImportValidateSettingsRequest,
    ) -> Result<(), AssetRegistryError> {
        self.settings_schema().validate(&request.settings)?;
        Ok(())
    }

    fn analyze(&self, request: &ImportAnalyzeRequest)
        -> Result<ImportAnalysis, AssetRegistryError>;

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
