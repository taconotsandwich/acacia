use std::collections::{HashMap, HashSet};
#[cfg(any(feature = "authoring", test))]
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::error::AssetRegistryError;
use crate::validate_profile_cache_key;

pub const IMPORT_MANIFEST_SCHEMA: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ManifestKey {
    pub source_path: String,
    pub profile_name: String,
}

impl ManifestKey {
    pub fn new(
        source_path: impl AsRef<str>,
        profile_name: impl Into<String>,
    ) -> Result<Self, AssetRegistryError> {
        let profile_name = profile_name.into();
        validate_profile_cache_key(&profile_name)?;
        Ok(Self {
            source_path: normalize_manifest_path(source_path.as_ref())?,
            profile_name,
        })
    }
}

/// One file involved in the input fingerprint. A missing `content_hash`
/// records that the path did not exist when the import completed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FingerprintInput {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
}

/// The output state of an asset dependency when the source was imported. A
/// missing `output_hash` records an unresolved or missing dependency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DependencySnapshot {
    pub asset_id: AssetId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_hash: Option<String>,
}

/// One exact cache artifact emitted by an import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestOutput {
    pub asset_id: AssetId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subasset: Option<String>,
    pub type_name: String,
    pub output_path: String,
    pub output_hash: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<AssetId>,
}

/// Complete import state for one normalized source path and platform profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportRecord {
    pub source_path: String,
    pub profile_name: String,
    pub importer_id: String,
    pub algorithm_version: String,
    pub input_fingerprint: String,
    pub fingerprint_inputs: Vec<FingerprintInput>,
    pub dependency_snapshots: Vec<DependencySnapshot>,
    pub outputs: Vec<ManifestOutput>,
}

#[cfg(any(feature = "authoring", test))]
#[derive(Debug, Deserialize)]
struct ManifestSchema {
    schema: u32,
}

#[cfg(any(feature = "authoring", test))]
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFile {
    schema: u32,
    records: Vec<ImportRecord>,
}

#[derive(Debug, Clone)]
pub struct ImportManifest {
    records: HashMap<ManifestKey, ImportRecord>,
}

impl ImportManifest {
    pub fn new() -> Self {
        Self {
            records: HashMap::new(),
        }
    }

    /// Parse only the current generated-manifest schema. The preliminary
    /// schema read lets callers distinguish a stale generated manifest from a
    /// malformed current one without interpreting the stale record shape.
    #[cfg(any(feature = "authoring", test))]
    pub fn from_toml(source: &str) -> Result<Self, AssetRegistryError> {
        let schema: ManifestSchema = toml::from_str(source)?;
        if schema.schema != IMPORT_MANIFEST_SCHEMA {
            return Err(AssetRegistryError::UnsupportedSchema {
                kind: "import manifest",
                version: schema.schema,
                expected: IMPORT_MANIFEST_SCHEMA,
            });
        }

        let file: ManifestFile = toml::from_str(source)?;
        let mut manifest = Self::new();
        for record in file.records {
            manifest.insert_new(record)?;
        }
        Ok(manifest)
    }

    #[cfg(any(feature = "authoring", test))]
    pub fn to_toml(&self) -> Result<String, AssetRegistryError> {
        let mut records = self
            .records
            .values()
            .cloned()
            .map(canonicalize_record)
            .collect::<Result<Vec<_>, _>>()?;
        records.sort_by(|a, b| {
            a.source_path
                .cmp(&b.source_path)
                .then_with(|| a.profile_name.cmp(&b.profile_name))
        });
        Ok(toml::to_string(&ManifestFile {
            schema: IMPORT_MANIFEST_SCHEMA,
            records,
        })?)
    }

    pub fn upsert(
        &mut self,
        record: ImportRecord,
    ) -> Result<Option<ImportRecord>, AssetRegistryError> {
        let record = canonicalize_record(record)?;
        let key = ManifestKey::new(&record.source_path, record.profile_name.clone())?;
        self.validate_output_ownership(&record, Some(&key))?;
        Ok(self.records.insert(key, record))
    }

    pub fn remove_source(&mut self, source_path: &str) -> Vec<ImportRecord> {
        let Ok(source_path) = normalize_manifest_path(source_path) else {
            return Vec::new();
        };
        let keys: Vec<ManifestKey> = self
            .records
            .keys()
            .filter(|key| key.source_path == source_path)
            .cloned()
            .collect();
        keys.into_iter()
            .filter_map(|key| self.records.remove(&key))
            .collect()
    }

    pub fn remove_for_profile(
        &mut self,
        source_path: &str,
        profile_name: &str,
    ) -> Option<ImportRecord> {
        let key = ManifestKey::new(source_path, profile_name.to_string()).ok()?;
        self.records.remove(&key)
    }

    pub fn get_for_profile(&self, source_path: &str, profile_name: &str) -> Option<&ImportRecord> {
        let key = ManifestKey::new(source_path, profile_name.to_string()).ok()?;
        self.records.get(&key)
    }

    pub fn needs_reimport(
        &self,
        source_path: &str,
        profile_name: &str,
        importer_id: &str,
        algorithm_version: &str,
        input_fingerprint: &str,
    ) -> bool {
        self.get_for_profile(source_path, profile_name)
            .is_none_or(|record| {
                record.importer_id != importer_id
                    || record.algorithm_version != algorithm_version
                    || record.input_fingerprint != input_fingerprint
            })
    }

    pub fn record_for_output(
        &self,
        asset_id: AssetId,
        profile_name: &str,
    ) -> Option<&ImportRecord> {
        self.records.values().find(|record| {
            record.profile_name == profile_name
                && record
                    .outputs
                    .iter()
                    .any(|output| output.asset_id == asset_id)
        })
    }

    pub fn output_for_profile(
        &self,
        asset_id: AssetId,
        profile_name: &str,
    ) -> Option<&ManifestOutput> {
        self.record_for_output(asset_id, profile_name)
            .and_then(|record| {
                record
                    .outputs
                    .iter()
                    .find(|output| output.asset_id == asset_id)
            })
    }

    pub fn dependencies_of(&self, asset_id: AssetId, profile_name: &str) -> Vec<AssetId> {
        self.output_for_profile(asset_id, profile_name)
            .map(|output| output.dependencies.clone())
            .unwrap_or_default()
    }

    pub fn dependents_of(&self, asset_id: AssetId, profile_name: &str) -> Vec<AssetId> {
        let mut dependents: Vec<AssetId> = self
            .records
            .values()
            .filter(|record| record.profile_name == profile_name)
            .flat_map(|record| record.outputs.iter())
            .filter(|output| output.dependencies.contains(&asset_id))
            .map(|output| output.asset_id)
            .collect();
        normalize_dependencies(&mut dependents);
        dependents
    }

    pub fn dependent_sources_of(&self, asset_id: AssetId, profile_name: &str) -> Vec<String> {
        let mut sources: Vec<String> = self
            .records
            .values()
            .filter(|record| {
                record.profile_name == profile_name
                    && record
                        .outputs
                        .iter()
                        .any(|output| output.dependencies.contains(&asset_id))
            })
            .map(|record| record.source_path.clone())
            .collect();
        sources.sort();
        sources.dedup();
        sources
    }

    pub fn all_records(&self) -> impl Iterator<Item = &ImportRecord> {
        self.records.values()
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    #[cfg(any(feature = "authoring", test))]
    fn insert_new(&mut self, record: ImportRecord) -> Result<(), AssetRegistryError> {
        let record = canonicalize_record(record)?;
        let key = ManifestKey::new(&record.source_path, record.profile_name.clone())?;
        if self.records.contains_key(&key) {
            return Err(AssetRegistryError::Duplicate(format!(
                "import record for {} ({})",
                key.source_path, key.profile_name
            )));
        }
        self.validate_output_ownership(&record, None)?;
        self.records.insert(key, record);
        Ok(())
    }

    fn validate_output_ownership(
        &self,
        candidate: &ImportRecord,
        replacing: Option<&ManifestKey>,
    ) -> Result<(), AssetRegistryError> {
        for (key, record) in &self.records {
            if replacing == Some(key) {
                continue;
            }
            for output in &candidate.outputs {
                for existing in &record.outputs {
                    if record.profile_name == candidate.profile_name
                        && existing.asset_id == output.asset_id
                    {
                        return Err(AssetRegistryError::Duplicate(format!(
                            "manifest output {} for profile {}",
                            output.asset_id, candidate.profile_name
                        )));
                    }
                    if existing.output_path == output.output_path {
                        return Err(AssetRegistryError::Duplicate(format!(
                            "manifest output path {}",
                            output.output_path
                        )));
                    }
                }
            }
        }
        Ok(())
    }
}

impl Default for ImportManifest {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(feature = "authoring", test))]
pub fn read_import_output(
    cache_dir: &Path,
    profile_name: &str,
    asset_id: AssetId,
) -> Result<Option<Vec<u8>>, AssetRegistryError> {
    validate_profile_cache_key(profile_name)?;
    let manifest_path = cache_dir.join("import.manifest");
    let manifest = ImportManifest::from_toml(&std::fs::read_to_string(&manifest_path)?)?;
    let Some(record) = manifest.record_for_output(asset_id, profile_name) else {
        return Ok(None);
    };
    if !import_record_outputs_are_valid(cache_dir, record)? {
        return Err(AssetRegistryError::Import(format!(
            "import output {} for profile '{}' failed exact cache validation under {}",
            asset_id,
            profile_name,
            cache_dir.display()
        )));
    }
    let output = record
        .outputs
        .iter()
        .find(|output| output.asset_id == asset_id)
        .expect("record_for_output returned the owning record");
    Ok(Some(std::fs::read(std::fs::canonicalize(
        &output.output_path,
    )?)?))
}

#[cfg(any(feature = "authoring", test))]
pub fn import_record_outputs_are_valid(
    cache_dir: &Path,
    record: &ImportRecord,
) -> Result<bool, AssetRegistryError> {
    validate_profile_cache_key(&record.profile_name)?;
    if record.outputs.is_empty() {
        return Ok(false);
    }

    let cache_root = match std::fs::canonicalize(cache_dir) {
        Ok(path) => path,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    let profile_dir = cache_dir.join(&record.profile_name);
    let profile_metadata = match std::fs::symlink_metadata(&profile_dir) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    if !profile_metadata.file_type().is_dir() {
        return Ok(false);
    }
    let profile_root = std::fs::canonicalize(&profile_dir)?;
    if !profile_root.starts_with(&cache_root) {
        return Ok(false);
    }

    for output in &record.outputs {
        let recorded_path = PathBuf::from(&output.output_path);
        let metadata = match std::fs::symlink_metadata(&recorded_path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        if !metadata.file_type().is_file() {
            return Ok(false);
        }
        let resolved = std::fs::canonicalize(&recorded_path)?;
        let Ok(relative) = resolved.strip_prefix(&profile_root) else {
            return Ok(false);
        };
        if relative.as_os_str().is_empty()
            || relative
                .components()
                .any(|component| !matches!(component, std::path::Component::Normal(_)))
            || crate::hash_file(&resolved)? != output.output_hash
        {
            return Ok(false);
        }
    }
    Ok(true)
}

pub fn normalize_manifest_path(path: &str) -> Result<String, AssetRegistryError> {
    let standardized = path.replace('\\', "/");
    let prefix = if standardized.starts_with("//") {
        "//"
    } else if standardized.starts_with('/') {
        "/"
    } else {
        ""
    };
    let mut components: Vec<&str> = Vec::new();
    for component in standardized.split('/') {
        match component {
            "" | "." => {}
            ".." => {
                let can_pop = components
                    .last()
                    .is_some_and(|part| *part != ".." && !part.ends_with(':'));
                if can_pop {
                    components.pop();
                } else if prefix.is_empty() {
                    components.push(component);
                }
            }
            _ => components.push(component),
        }
    }

    let joined = components.join("/");
    let normalized = format!("{prefix}{joined}");
    if normalized.is_empty() || normalized == "/" || normalized == "//" {
        return Err(AssetRegistryError::Import(
            "manifest path must identify a file".to_string(),
        ));
    }
    Ok(normalized)
}

fn canonicalize_record(mut record: ImportRecord) -> Result<ImportRecord, AssetRegistryError> {
    record.source_path = normalize_manifest_path(&record.source_path)?;
    validate_profile_cache_key(&record.profile_name)?;
    validate_canonical_value("manifest importer_id", &record.importer_id)?;
    validate_canonical_value("manifest algorithm_version", &record.algorithm_version)?;
    validate_canonical_value("manifest input_fingerprint", &record.input_fingerprint)?;

    for input in &mut record.fingerprint_inputs {
        input.path = normalize_manifest_path(&input.path)?;
        if let Some(hash) = &input.content_hash {
            validate_canonical_value("fingerprint input content_hash", hash)?;
        }
    }
    record
        .fingerprint_inputs
        .sort_by(|a, b| a.path.cmp(&b.path));
    if record
        .fingerprint_inputs
        .windows(2)
        .any(|pair| pair[0].path == pair[1].path)
    {
        return Err(AssetRegistryError::Duplicate(
            "fingerprint input".to_string(),
        ));
    }

    for snapshot in &record.dependency_snapshots {
        if let Some(hash) = &snapshot.output_hash {
            validate_canonical_value("dependency output_hash", hash)?;
        }
    }
    record
        .dependency_snapshots
        .sort_by_key(|snapshot| snapshot.asset_id.to_string());
    reject_duplicate_asset_ids(
        record
            .dependency_snapshots
            .iter()
            .map(|snapshot| snapshot.asset_id),
        "dependency snapshot",
    )?;

    for output in &mut record.outputs {
        if let Some(subasset) = &output.subasset {
            validate_canonical_value("manifest output subasset", subasset)?;
        }
        validate_canonical_value("manifest output type_name", &output.type_name)?;
        output.output_path = normalize_manifest_path(&output.output_path)?;
        validate_canonical_value("manifest output_hash", &output.output_hash)?;
        normalize_dependencies(&mut output.dependencies);
    }
    let mut output_paths = HashSet::with_capacity(record.outputs.len());
    for output in &record.outputs {
        if !output_paths.insert(output.output_path.as_str()) {
            return Err(AssetRegistryError::Duplicate(format!(
                "manifest output path {}",
                output.output_path
            )));
        }
    }
    record.outputs.sort_by(|a, b| {
        a.asset_id
            .to_string()
            .cmp(&b.asset_id.to_string())
            .then_with(|| a.subasset.cmp(&b.subasset))
            .then_with(|| a.output_path.cmp(&b.output_path))
    });
    reject_duplicate_asset_ids(
        record.outputs.iter().map(|output| output.asset_id),
        "manifest output",
    )?;

    let mut dependency_ids: Vec<AssetId> = record
        .outputs
        .iter()
        .flat_map(|output| output.dependencies.iter().copied())
        .collect();
    normalize_dependencies(&mut dependency_ids);
    let snapshot_ids: Vec<AssetId> = record
        .dependency_snapshots
        .iter()
        .map(|snapshot| snapshot.asset_id)
        .collect();
    if snapshot_ids != dependency_ids {
        return Err(AssetRegistryError::Import(
            "manifest dependency snapshots must exactly match output dependencies".to_string(),
        ));
    }

    Ok(record)
}

fn validate_canonical_value(name: &str, value: &str) -> Result<(), AssetRegistryError> {
    if value.is_empty() || value.trim() != value {
        return Err(AssetRegistryError::Import(format!(
            "{name} must be nonempty and canonical"
        )));
    }
    Ok(())
}

fn reject_duplicate_asset_ids(
    ids: impl IntoIterator<Item = AssetId>,
    name: &str,
) -> Result<(), AssetRegistryError> {
    let mut ids: Vec<AssetId> = ids.into_iter().collect();
    let original_len = ids.len();
    normalize_dependencies(&mut ids);
    if ids.len() != original_len {
        return Err(AssetRegistryError::Duplicate(name.to_string()));
    }
    Ok(())
}

fn normalize_dependencies(dependencies: &mut Vec<AssetId>) {
    dependencies.sort_by_key(|id| id.to_string());
    dependencies.dedup();
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;
