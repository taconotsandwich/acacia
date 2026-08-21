use std::collections::HashMap;

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::error::AssetRegistryError;
use crate::importer::is_canonical_importer_token;
use crate::importer_settings::ImporterSettings;
use crate::uri::{AssetKey, AssetUriError};

mod mutations;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImporterBinding {
    importer_id: String,
    settings: ImporterSettings,
}

impl ImporterBinding {
    pub(crate) fn new(
        importer_id: impl Into<String>,
        settings: ImporterSettings,
    ) -> Result<Self, AssetRegistryError> {
        let binding = Self {
            importer_id: importer_id.into(),
            settings,
        };
        validate_importer_binding(&binding)?;
        Ok(binding)
    }

    pub fn importer_id(&self) -> &str {
        &self.importer_id
    }

    pub fn settings(&self) -> &ImporterSettings {
        &self.settings
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryEntry {
    pub(crate) id: AssetId,
    pub(crate) path: String,
    pub(crate) key: AssetKey,
    pub(crate) type_name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) labels: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) importer: Option<ImporterBinding>,
    #[serde(skip)]
    pub(crate) file_id: Option<u64>,
}

impl RegistryEntry {
    pub fn id(&self) -> AssetId {
        self.id
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn key(&self) -> &AssetKey {
        &self.key
    }

    pub fn type_name(&self) -> &str {
        &self.type_name
    }

    pub fn labels(&self) -> &[String] {
        &self.labels
    }

    pub fn importer(&self) -> Option<&ImporterBinding> {
        self.importer.as_ref()
    }

    pub fn file_id(&self) -> Option<u64> {
        self.file_id
    }
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RegistryFile {
    schema: u32,
    assets: Vec<RegistryEntry>,
}

pub const REGISTRY_SCHEMA: u32 = 2;

#[derive(Clone)]
pub struct AssetRegistry {
    entries: Vec<RegistryEntry>,
    by_id: HashMap<AssetId, usize>,
    by_path: HashMap<String, usize>,
    by_key: HashMap<AssetKey, usize>,
}

impl AssetRegistry {
    pub fn new() -> Self {
        AssetRegistry {
            entries: Vec::new(),
            by_id: HashMap::new(),
            by_path: HashMap::new(),
            by_key: HashMap::new(),
        }
    }

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    pub fn from_toml(s: &str) -> Result<Self, AssetRegistryError> {
        let file: RegistryFile = toml::from_str(s)?;
        if file.schema != REGISTRY_SCHEMA {
            return Err(AssetRegistryError::UnsupportedSchema {
                kind: "asset registry",
                version: file.schema,
                expected: REGISTRY_SCHEMA,
            });
        }
        let mut registry = AssetRegistry::new();
        for mut entry in file.assets {
            canonicalize_labels(&mut entry.labels);
            validate_type_name(&entry)?;
            validate_entry_path(&entry)?;
            validate_entry_importer(&entry)?;
            entry.file_id = None;
            let idx = registry.entries.len();
            if registry.by_id.insert(entry.id, idx).is_some() {
                return Err(AssetRegistryError::Duplicate(entry.id.to_string()));
            }
            if registry.by_path.insert(entry.path.clone(), idx).is_some() {
                return Err(AssetRegistryError::Duplicate(entry.path.clone()));
            }
            if registry.by_key.insert(entry.key.clone(), idx).is_some() {
                return Err(AssetRegistryError::Duplicate(entry.key.to_string()));
            }
            registry.entries.push(entry);
        }
        registry.validate_generated_subassets()?;
        registry.validate_package_identities()?;
        Ok(registry)
    }

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    pub fn to_toml(&self) -> Result<String, AssetRegistryError> {
        for entry in &self.entries {
            validate_type_name(entry)?;
            validate_entry_path(entry)?;
            validate_entry_importer(entry)?;
        }
        self.validate_generated_subassets()?;
        self.validate_package_identities()?;
        let mut assets = self.entries.clone();
        for entry in &mut assets {
            canonicalize_labels(&mut entry.labels);
        }
        assets.sort_by(|left, right| {
            left.key
                .as_str()
                .cmp(right.key.as_str())
                .then_with(|| left.id.to_string().cmp(&right.id.to_string()))
        });
        let file = RegistryFile {
            schema: REGISTRY_SCHEMA,
            assets,
        };
        Ok(toml::to_string(&file)?)
    }

    pub fn register_authored_source(
        &mut self,
        path: &str,
        type_name: impl Into<String>,
    ) -> Result<AssetId, AssetRegistryError> {
        let key = project_key_for_path(path)?;
        if key.fragment().is_some() {
            return Err(AssetRegistryError::Import(format!(
                "authored source '{path}' cannot be a subasset"
            )));
        }
        self.register_entry(
            path,
            key,
            None,
            validate_registration_type(type_name.into())?,
            RegistrationKind::AuthoredSource,
        )
    }

    pub(crate) fn register_imported_source(
        &mut self,
        path: &str,
        type_name: impl Into<String>,
        importer: ImporterBinding,
    ) -> Result<AssetId, AssetRegistryError> {
        let key = project_key_for_path(path)?;
        if key.fragment().is_some() {
            return Err(AssetRegistryError::Import(format!(
                "imported source '{path}' cannot be a subasset"
            )));
        }
        validate_importer_binding(&importer)?;
        self.register_entry(
            path,
            key,
            None,
            validate_registration_type(type_name.into())?,
            RegistrationKind::ImportedSource(importer),
        )
    }

    pub fn register_generated_subasset(
        &mut self,
        source_id: AssetId,
        fragment: &str,
        type_name: impl Into<String>,
    ) -> Result<AssetId, AssetRegistryError> {
        let source = self
            .lookup(source_id)
            .ok_or_else(|| AssetRegistryError::NotFound(source_id.to_string()))?;
        let source_key = &source.key;
        if source.importer.is_none()
            || source_key.scheme() != "project"
            || source_key.fragment().is_some()
        {
            return Err(AssetRegistryError::Import(format!(
                "asset '{}' is not an importer-owned project source",
                source.path
            )));
        }
        let key = source_key.with_subasset(fragment).map_err(asset_key_err)?;
        if key.fragment() != Some(fragment) {
            return Err(AssetRegistryError::InvalidAssetKey(format!(
                "generated subasset fragment '{fragment}' is not canonical"
            )));
        }
        let path = canonical_path_for_key(&key);
        let id = AssetId::subasset(source_id, fragment);
        self.register_entry(
            &path,
            key,
            Some(id),
            validate_registration_type(type_name.into())?,
            RegistrationKind::GeneratedSubasset,
        )
    }

    pub fn register_package_asset(
        &mut self,
        path: &str,
        key: AssetKey,
        type_name: impl Into<String>,
    ) -> Result<AssetId, AssetRegistryError> {
        if key.scheme() != "pkg" {
            return Err(AssetRegistryError::InvalidAssetKey(format!(
                "package asset '{path}' requires a package key"
            )));
        }
        let id = key.deterministic_id();
        self.register_entry(
            path,
            key,
            Some(id),
            validate_registration_type(type_name.into())?,
            RegistrationKind::PackageAsset,
        )
    }

    fn register_entry(
        &mut self,
        path: &str,
        key: AssetKey,
        explicit_id: Option<AssetId>,
        type_name: String,
        kind: RegistrationKind,
    ) -> Result<AssetId, AssetRegistryError> {
        validate_path_for_key(path, &key)?;
        if let Some(&idx) = self.by_path.get(path) {
            let existing = &self.entries[idx];
            let existing_id = existing.id;
            if explicit_id.is_some_and(|id| id != existing.id) || existing.key != key {
                return Err(AssetRegistryError::Duplicate(path.to_string()));
            }
            update_existing_entry(&mut self.entries[idx], kind, type_name)?;
            return Ok(existing_id);
        }
        if let Some(&idx) = self.by_key.get(&key) {
            let existing = &self.entries[idx];
            let existing_id = existing.id;
            if explicit_id.is_some_and(|id| id != existing.id) || existing.path != path {
                return Err(AssetRegistryError::Duplicate(key.to_string()));
            }
            update_existing_entry(&mut self.entries[idx], kind, type_name)?;
            return Ok(existing_id);
        }
        if let Some(id) = explicit_id {
            if self.by_id.contains_key(&id) {
                return Err(AssetRegistryError::Duplicate(id.to_string()));
            }
        }

        let id = explicit_id.unwrap_or_default();
        let idx = self.entries.len();
        #[cfg(unix)]
        let file_id = {
            use std::os::unix::fs::MetadataExt;
            std::fs::metadata(path).ok().map(|m| m.ino())
        };
        #[cfg(not(unix))]
        let file_id: Option<u64> = None;
        let entry = RegistryEntry {
            id,
            path: path.to_string(),
            key: key.clone(),
            type_name,
            labels: Vec::new(),
            importer: kind.into_importer(),
            file_id,
        };
        self.by_id.insert(id, idx);
        self.by_path.insert(path.to_string(), idx);
        self.by_key.insert(key, idx);
        self.entries.push(entry);
        Ok(id)
    }

    pub fn set_output_type(
        &mut self,
        id: AssetId,
        type_name: impl Into<String>,
    ) -> Result<(), AssetRegistryError> {
        let type_name = validate_registration_type(type_name.into())?;
        let index = self
            .by_id
            .get(&id)
            .copied()
            .ok_or_else(|| AssetRegistryError::NotFound(id.to_string()))?;
        self.entries[index].type_name = type_name;
        Ok(())
    }

    pub(crate) fn replace_validated_importer_settings(
        &mut self,
        id: AssetId,
        importer_id: &str,
        settings: ImporterSettings,
    ) -> Result<(), AssetRegistryError> {
        let index = self
            .by_id
            .get(&id)
            .copied()
            .ok_or_else(|| AssetRegistryError::NotFound(id.to_string()))?;
        let entry = &mut self.entries[index];
        let binding = entry.importer.as_mut().ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "asset '{}' is not owned by an importer",
                entry.path
            ))
        })?;
        if binding.importer_id != importer_id {
            return Err(AssetRegistryError::Import(format!(
                "asset '{}' is owned by importer '{}', not '{}'",
                entry.path, binding.importer_id, importer_id
            )));
        }
        binding.settings = settings;
        Ok(())
    }

    pub fn lookup(&self, id: AssetId) -> Option<&RegistryEntry> {
        self.by_id.get(&id).map(|&idx| &self.entries[idx])
    }

    pub fn lookup_by_path(&self, path: &str) -> Option<&RegistryEntry> {
        self.by_path.get(path).map(|&idx| &self.entries[idx])
    }

    pub fn lookup_by_key(&self, key: &AssetKey) -> Option<&RegistryEntry> {
        self.by_key.get(key).map(|&idx| &self.entries[idx])
    }

    pub fn lookup_by_file_id(&self, file_id: u64) -> Option<AssetId> {
        self.entries
            .iter()
            .find(|e| e.file_id == Some(file_id))
            .map(|e| e.id)
    }

    pub fn all_entries(&self) -> &[RegistryEntry] {
        &self.entries
    }

    pub fn remove(&mut self, id: AssetId) -> Option<RegistryEntry> {
        let index = self.by_id.get(&id).copied()?;
        let removed = self.entries.remove(index);
        self.rebuild_indexes();
        Some(removed)
    }

    fn rebuild_indexes(&mut self) {
        self.by_id.clear();
        self.by_path.clear();
        self.by_key.clear();
        for (index, entry) in self.entries.iter().enumerate() {
            self.by_id.insert(entry.id, index);
            self.by_path.insert(entry.path.clone(), index);
            self.by_key.insert(entry.key.clone(), index);
        }
    }

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    fn validate_generated_subassets(&self) -> Result<(), AssetRegistryError> {
        for entry in &self.entries {
            let key = &entry.key;
            if key.scheme() != "project" {
                continue;
            }
            let Some(fragment) = key.fragment() else {
                continue;
            };
            let source_path = key.path_without_scheme();
            let source = self.lookup_by_path(source_path).ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "generated subasset '{}' has no source owner '{}'",
                    entry.path, source_path
                ))
            })?;
            let source_key = &source.key;
            if source_key.scheme() != "project"
                || source_key.fragment().is_some()
                || source.importer.is_none()
            {
                return Err(AssetRegistryError::Import(format!(
                    "generated subasset '{}' is not owned by an imported project source",
                    entry.path
                )));
            }
            let expected_id = AssetId::subasset(source.id, fragment);
            if entry.id != expected_id {
                return Err(AssetRegistryError::Import(format!(
                    "generated subasset '{}' has id {}, expected {} from source {} and fragment '{}'",
                    entry.path, entry.id, expected_id, source.id, fragment
                )));
            }
        }
        Ok(())
    }

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    fn validate_package_identities(&self) -> Result<(), AssetRegistryError> {
        for entry in &self.entries {
            if entry.key.scheme() != "pkg" {
                continue;
            }
            let expected_id = entry.key.deterministic_id();
            if entry.id != expected_id {
                return Err(AssetRegistryError::InvalidAssetKey(format!(
                    "package asset '{}' has id {}, expected {} from canonical key '{}'",
                    entry.path, entry.id, expected_id, entry.key
                )));
            }
        }
        Ok(())
    }
}

pub(crate) fn canonicalize_labels(labels: &mut Vec<String>) {
    labels.sort();
    labels.dedup();
}

enum RegistrationKind {
    AuthoredSource,
    ImportedSource(ImporterBinding),
    GeneratedSubasset,
    PackageAsset,
}

impl RegistrationKind {
    fn into_importer(self) -> Option<ImporterBinding> {
        match self {
            Self::ImportedSource(importer) => Some(importer),
            Self::AuthoredSource | Self::GeneratedSubasset | Self::PackageAsset => None,
        }
    }
}

fn update_existing_entry(
    entry: &mut RegistryEntry,
    kind: RegistrationKind,
    type_name: String,
) -> Result<(), AssetRegistryError> {
    match (entry.importer.as_ref(), kind) {
        (None, RegistrationKind::AuthoredSource)
        | (None, RegistrationKind::GeneratedSubasset)
        | (None, RegistrationKind::PackageAsset) => {
            entry.type_name = type_name;
            Ok(())
        }
        (Some(existing), RegistrationKind::ImportedSource(requested))
            if existing.importer_id == requested.importer_id =>
        {
            entry.type_name = type_name;
            Ok(())
        }
        (Some(existing), RegistrationKind::ImportedSource(requested)) => {
            Err(AssetRegistryError::Import(format!(
                "asset '{}' is owned by importer '{}', not '{}'",
                entry.path, existing.importer_id, requested.importer_id
            )))
        }
        (None, RegistrationKind::ImportedSource(requested)) => {
            Err(AssetRegistryError::Import(format!(
                "authored asset '{}' cannot be registered as importer-owned by '{}'",
                entry.path, requested.importer_id
            )))
        }
        (Some(existing), _) => Err(AssetRegistryError::Import(format!(
            "importer-owned asset '{}' cannot be registered without importer '{}'",
            entry.path, existing.importer_id
        ))),
    }
}

fn project_key_for_path(path: &str) -> Result<AssetKey, AssetRegistryError> {
    let key = AssetKey::project(path).map_err(asset_key_err)?;
    validate_path_for_key(path, &key)?;
    Ok(key)
}

fn asset_key_err(err: AssetUriError) -> AssetRegistryError {
    AssetRegistryError::InvalidAssetKey(err.to_string())
}

fn validate_registration_type(type_name: String) -> Result<String, AssetRegistryError> {
    if type_name.is_empty() || type_name.trim() != type_name {
        return Err(AssetRegistryError::Import(
            "asset type identifier must be nonempty and canonical".to_string(),
        ));
    }
    Ok(type_name)
}

fn validate_importer_binding(binding: &ImporterBinding) -> Result<(), AssetRegistryError> {
    let id = binding.importer_id.as_str();
    if id.is_empty() || !is_canonical_importer_token(id) {
        return Err(AssetRegistryError::Import(format!(
            "invalid importer identifier '{}'",
            binding.importer_id
        )));
    }
    Ok(())
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn validate_type_name(entry: &RegistryEntry) -> Result<(), AssetRegistryError> {
    let type_name = entry.type_name.as_str();
    if type_name.is_empty() || type_name.trim() != type_name {
        return Err(AssetRegistryError::Import(format!(
            "asset {} has an invalid canonical type identifier",
            entry.id
        )));
    }
    Ok(())
}

fn canonical_path_for_key(key: &AssetKey) -> String {
    if key.scheme() == "project" {
        let mut path = key.path_without_scheme().to_string();
        if let Some(fragment) = key.fragment() {
            path.push('#');
            path.push_str(fragment);
        }
        path
    } else {
        key.to_string()
    }
}

fn validate_path_for_key(path: &str, key: &AssetKey) -> Result<(), AssetRegistryError> {
    let canonical = canonical_path_for_key(key);
    if path != canonical {
        return Err(AssetRegistryError::InvalidAssetKey(format!(
            "asset path '{path}' does not match canonical key path '{canonical}'"
        )));
    }
    Ok(())
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn validate_entry_path(entry: &RegistryEntry) -> Result<(), AssetRegistryError> {
    validate_path_for_key(&entry.path, &entry.key)
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn validate_entry_importer(entry: &RegistryEntry) -> Result<(), AssetRegistryError> {
    if let Some(binding) = &entry.importer {
        validate_importer_binding(binding)?;
        if entry.key.scheme() != "project" || entry.key.fragment().is_some() {
            return Err(AssetRegistryError::Import(format!(
                "only project source assets can carry an importer binding; '{}' cannot",
                entry.path
            )));
        }
    }
    Ok(())
}

impl Default for AssetRegistry {
    fn default() -> Self {
        AssetRegistry::new()
    }
}

#[cfg(test)]
#[path = "tests/registry/mod.rs"]
mod tests;
