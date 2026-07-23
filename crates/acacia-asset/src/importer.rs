use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::error::AssetRegistryError;
use crate::import_action::{
    ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportValidateSettingsRequest,
};
use crate::importer_settings::{ImporterSettings, ImporterSettingsSchema};
use crate::registry::{AssetRegistry, RegistryEntry};
use crate::target::ImportTarget;

/// Cache directory for one exact target under `cache_root`.
pub fn target_cache_dir(cache_root: &Path, target: &ImportTarget) -> PathBuf {
    cache_root.join(target.cache_key())
}

/// Default cache file path for `asset_id` under `cache_root`, keyed by the exact target.
///
/// Importers use this as an output starting point and may choose another
/// extension. Consumers resolve the exact emitted path from `ImportManifest`.
pub fn target_cache_path(cache_root: &Path, target: &ImportTarget, asset_id: AssetId) -> PathBuf {
    target_cache_dir(cache_root, target).join(format!("{asset_id}.bin"))
}

/// Import manifest for one exact target under `cache_root`.
pub fn target_import_manifest_path(cache_root: &Path, target: &ImportTarget) -> PathBuf {
    target_cache_dir(cache_root, target).join("import.manifest")
}

/// The editor-facing import cache root for a project:
/// `{project_root}/.acacia-cache/imports`.
///
/// A project has TWO import-cache layouts under `.acacia-cache/`, and they are
/// intentionally distinct:
///
/// - This one, `.acacia-cache/imports/<target>/`, contains one target manifest
///   plus its artifacts. It is written by the `acacia import` and
///   `acacia import-model` CLIs and the editor's import watcher, and read by
///   everything editor-facing (thumbnails, viewport, play mode, node-instance
///   expansion).
/// - Packed game builds use a separate cache owned by `acacia-build`
///   (`.acacia-cache/<target>/...`, `BuildContext::cache_dir`), re-imported
///   per build target. The two never share files.
///
/// Every writer and reader of the editor-facing cache must derive its root
/// from this helper and its target directory via [`target_cache_dir`] so the
/// layout cannot drift between them.
pub fn project_import_cache_dir(project_root: &Path) -> PathBuf {
    project_root.join(".acacia-cache").join("imports")
}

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
#[serde(deny_unknown_fields)]
pub struct ImporterCatalogEntry {
    metadata: ImporterMetadata,
    settings_schema: ImporterSettingsSchema,
}

impl ImporterCatalogEntry {
    pub fn new(metadata: ImporterMetadata, settings_schema: ImporterSettingsSchema) -> Self {
        Self {
            metadata,
            settings_schema,
        }
    }

    pub fn from_importer(importer: &dyn Importer) -> Self {
        Self {
            metadata: importer.metadata(),
            settings_schema: importer.settings_schema(),
        }
    }

    pub fn metadata(&self) -> &ImporterMetadata {
        &self.metadata
    }

    pub fn settings_schema(&self) -> &ImporterSettingsSchema {
        &self.settings_schema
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
        for entry in &mut importers {
            validate_importer_metadata(&mut entry.metadata)?;
            entry
                .settings_schema
                .validate(&entry.settings_schema.defaults())
                .map_err(|source| ImporterCatalogError::InvalidSettingsDefaults {
                    id: entry.metadata.id.clone(),
                    source,
                })?;

            let id = entry.metadata.id.clone();
            if !importer_ids.insert(id.clone()) {
                return Err(ImporterCatalogError::DuplicateImporterId { id });
            }
            for extension in &entry.metadata.extensions {
                if let Some(owner_id) = extension_owners.insert(extension.clone(), id.clone()) {
                    return Err(ImporterCatalogError::DuplicateExtensionOwner {
                        extension: extension.clone(),
                        owner_id,
                        contender_id: id,
                    });
                }
            }
        }
        importers.sort_by(|left, right| left.metadata.id.cmp(&right.metadata.id));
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

    pub fn validate_registry_entry(&self, entry: &RegistryEntry) -> Result<(), AssetRegistryError> {
        if entry.key.scheme() != "project" || entry.key.fragment().is_some() {
            if entry.importer.is_some() {
                return Err(AssetRegistryError::Import(format!(
                    "asset '{}' cannot carry an importer binding",
                    entry.path
                )));
            }
            return Ok(());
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
                    .validate(binding.settings())
                    .map_err(|error| {
                        AssetRegistryError::Import(format!(
                            "asset '{}' has invalid settings for importer '{}': {error}",
                            entry.path,
                            binding.importer_id()
                        ))
                    })
            }
            (Some(binding), None) => Err(AssetRegistryError::Import(format!(
                "asset '{}' binds importer '{}', but its source is not importable",
                entry.path,
                binding.importer_id()
            ))),
            (None, Some(owner)) => Err(AssetRegistryError::Import(format!(
                "importable source '{}' is missing its '{}' importer binding",
                entry.path,
                owner.metadata().id
            ))),
            (None, None) => Ok(()),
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
            .find(|entry| entry.metadata.id == importer_id)
            .expect("validated importer binding must resolve through this catalog");
        owner.settings_schema.validate(&settings)?;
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
            owner.metadata.id.clone(),
            owner.settings_schema.defaults(),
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
        crate::ImporterBinding::new(owner.metadata.id.clone(), owner.settings_schema.defaults())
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
            .find(|entry| entry.metadata.extensions.contains(&extension))
    }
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

    fn execute(&self, request: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    use acacia_core::AssetId;

    use crate::{AssetKey, ImportExecuteRequest, ImporterSettings};

    struct CopyImporter;

    impl Importer for CopyImporter {
        fn metadata(&self) -> ImporterMetadata {
            ImporterMetadata::new(
                "test-copy",
                "1",
                "acacia-core",
                ["bin", "raw"],
                ImportStage::Source,
            )
        }

        fn settings_schema(&self) -> ImporterSettingsSchema {
            ImporterSettingsSchema::empty()
        }

        fn analyze(
            &self,
            _request: &ImportAnalyzeRequest,
        ) -> Result<ImportAnalysis, AssetRegistryError> {
            Ok(ImportAnalysis::new(self.metadata().algorithm_version)?)
        }

        fn execute(
            &self,
            request: &ImportExecuteRequest,
        ) -> Result<ImportResult, AssetRegistryError> {
            let source = std::fs::read(request.source_path())?;
            let output_path = format!("{}/{}.out", request.output_dir(), request.asset_id());
            std::fs::create_dir_all(request.output_dir())?;
            let mut f = std::fs::File::create(&output_path)?;
            f.write_all(&source)?;
            Ok(ImportResult::single(
                request.asset_id(),
                "BinaryAsset",
                output_path,
                request.dependencies().to_vec(),
            ))
        }
    }

    fn execute_request(
        asset_id: AssetId,
        source_path: &str,
        output_dir: &str,
        source_key: AssetKey,
        mut asset_ids_by_key: BTreeMap<AssetKey, AssetId>,
    ) -> ImportExecuteRequest {
        asset_ids_by_key.insert(source_key.clone(), asset_id);
        let references = asset_ids_by_key
            .keys()
            .filter(|key| *key != &source_key)
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        let analyze_request = ImportAnalyzeRequest::new(
            asset_id,
            source_key,
            source_path,
            "/project",
            ImporterSettings::empty(),
            ImportTarget::default(),
            asset_ids_by_key,
        )
        .unwrap();
        let analysis = ImportAnalysis::new("test")
            .unwrap()
            .with_resolved_asset_references(&analyze_request, references)
            .unwrap();
        ImportExecuteRequest::from_analysis(&analyze_request, &analysis, output_dir).unwrap()
    }

    #[test]
    fn importer_analysis_contains_explicit_identity_salt() {
        let importer = CopyImporter;
        let asset_id = AssetId::new();
        let source_key = AssetKey::project("assets/anything.bin").unwrap();
        let analysis = importer
            .analyze(
                &ImportAnalyzeRequest::new(
                    asset_id,
                    source_key.clone(),
                    "/tmp/anything.bin",
                    "/tmp",
                    importer.settings_schema().defaults(),
                    ImportTarget::default(),
                    BTreeMap::from([(source_key, asset_id)]),
                )
                .unwrap(),
            )
            .unwrap();
        assert_eq!(analysis.identity_salt(), "1");
        assert!(analysis.fingerprint_inputs().is_empty());
    }

    #[test]
    fn execute_request_can_be_created() {
        let id = AssetId::new();
        let request = execute_request(
            id,
            "assets/test.bin",
            ".acacia-cache",
            AssetKey::project("assets/test.bin").unwrap(),
            BTreeMap::new(),
        );
        assert_eq!(request.source_path(), "assets/test.bin");
        assert_eq!(request.output_dir(), ".acacia-cache");
        assert!(request.dependencies().is_empty());
        assert_eq!(request.target().role(), crate::ImportRole::Editor);
    }

    #[test]
    fn target_cache_path_joins_dir_target_and_id() {
        let id = AssetId::new();
        let target = ImportTarget::standard("android", crate::ImportRole::Client).unwrap();
        let path = target_cache_path(Path::new("/tmp/cache"), &target, id);
        assert_eq!(
            path,
            PathBuf::from(format!(
                "/tmp/cache/p7_android-a7_aarch64-rclient-fastc-m2048/{id}.bin"
            )),
            "helper must join the cache root, exact target key, and asset id"
        );
    }

    /// Pins the on-disk layout of the editor-facing import cache. Everything
    /// that reads or writes it goes through these helpers, so this literal
    /// assertion is the one place the layout is spelled out.
    #[test]
    fn project_import_cache_layout_is_pinned() {
        let root = Path::new("/proj");
        let target = ImportTarget::default();
        assert_eq!(
            project_import_cache_dir(root),
            PathBuf::from("/proj/.acacia-cache/imports")
        );
        assert_eq!(
            target_cache_dir(&project_import_cache_dir(root), &target),
            project_import_cache_dir(root).join(target.cache_key())
        );
        assert_eq!(
            target_import_manifest_path(&project_import_cache_dir(root), &target),
            target_cache_dir(&project_import_cache_dir(root), &target).join("import.manifest")
        );
        let id = AssetId::new();
        assert_eq!(
            target_cache_path(&project_import_cache_dir(root), &target, id),
            target_cache_dir(&project_import_cache_dir(root), &target).join(format!("{id}.bin"))
        );
    }

    #[test]
    fn execute_request_output_path_joins_output_directory() {
        let id = AssetId::new();
        let request = execute_request(
            id,
            "src.bin",
            "/tmp/output",
            AssetKey::project("assets/src.bin").unwrap(),
            BTreeMap::new(),
        );
        assert_eq!(
            request.output_path(id),
            Path::new("/tmp/output")
                .join(format!("{id}.bin"))
                .to_string_lossy()
                .to_string(),
            "output_path must be rooted in the private output directory"
        );
    }

    #[test]
    fn execute_request_derives_subassets_without_registry_map_reuse() {
        let source_id = AssetId::new();
        let registered_subasset_id = AssetId::new();
        let source_key = AssetKey::project("assets/sprites/agent.png").unwrap();
        let subasset_key = source_key.with_subasset("sprite/idle_down_0").unwrap();
        let request = execute_request(
            source_id,
            "/project/assets/sprites/agent.png",
            "/tmp/output",
            source_key,
            BTreeMap::from([(subasset_key, registered_subasset_id)]),
        );

        assert_eq!(
            request.subasset_id("sprite/idle_down_0").unwrap(),
            AssetId::subasset(source_id, "sprite/idle_down_0")
        );
        assert_eq!(
            request.subasset_id("sprite/new_frame").unwrap(),
            AssetId::subasset(source_id, "sprite/new_frame")
        );
    }

    #[test]
    fn execute_request_resolves_the_analysis_declared_canonical_reference() {
        let source_id = AssetId::new();
        let source_key = AssetKey::project("assets/models/hero.fbx").unwrap();
        let texture_id = AssetId::new();
        let texture_key = AssetKey::project("assets/textures/hair.png").unwrap();
        let request = execute_request(
            source_id,
            "/project/assets/models/hero.fbx",
            "/tmp/output",
            source_key,
            BTreeMap::from([(texture_key, texture_id)]),
        );

        assert_eq!(
            request.resolve_asset_reference("project://assets/textures/hair.png"),
            Some(texture_id)
        );
    }

    fn catalog_entry(
        id: &str,
        algorithm_identity: &str,
        package: &str,
        extensions: &[&str],
    ) -> ImporterCatalogEntry {
        ImporterCatalogEntry::new(
            ImporterMetadata::new(
                id,
                algorithm_identity,
                package,
                extensions,
                ImportStage::Source,
            ),
            ImporterSettingsSchema::empty(),
        )
    }

    #[test]
    fn catalog_canonicalizes_extensions_and_importer_order() {
        let catalog = ImporterCatalog::new(vec![
            catalog_entry("z-importer", "z1", "package-z", &["TXT", "bin"]),
            catalog_entry("a-importer", "a1", "package-a", &["PNG"]),
        ])
        .unwrap();

        assert_eq!(catalog.importers()[0].metadata().id, "a-importer");
        assert_eq!(catalog.importers()[0].metadata().extensions, ["png"]);
        assert_eq!(catalog.importers()[1].metadata().extensions, ["bin", "txt"]);
    }

    #[test]
    fn catalog_rejects_noncanonical_identity_and_ownership_conflicts() {
        assert_eq!(
            ImporterCatalog::new(vec![catalog_entry("Uppercase", "1", "package", &["bin"])])
                .unwrap_err(),
            ImporterCatalogError::MalformedId {
                id: "Uppercase".to_string()
            }
        );
        assert_eq!(
            ImporterCatalog::new(vec![catalog_entry("importer", "", "package", &["bin"])])
                .unwrap_err(),
            ImporterCatalogError::EmptyAlgorithmIdentity {
                id: "importer".to_string()
            }
        );
        assert!(matches!(
            ImporterCatalog::new(vec![
                catalog_entry("first", "1", "package", &["BIN"]),
                catalog_entry("second", "1", "package", &["bin"]),
            ]),
            Err(ImporterCatalogError::DuplicateExtensionOwner {
                extension,
                owner_id,
                contender_id,
            }) if extension == "bin" && owner_id == "first" && contender_id == "second"
        ));
    }
}
