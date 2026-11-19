use std::collections::{HashMap, HashSet};

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::{
    AssetKey, ImportActionIdentity, ImportAssetDependency, ImportTarget, Sha256Digest,
    error::AssetRegistryError,
};

pub const IMPORT_MANIFEST_SCHEMA: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestOutput {
    pub asset_id: AssetId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subasset: Option<String>,
    pub type_name: String,
    pub object_sha256: Sha256Digest,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<AssetId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportRecord {
    pub action: ImportActionIdentity,
    pub outputs: Vec<ManifestOutput>,
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
#[derive(Debug, Deserialize)]
struct ManifestSchema {
    schema: u32,
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFile {
    schema: u32,
    target: ImportTarget,
    records: Vec<ImportRecord>,
}

#[derive(Debug, Clone)]
pub struct ImportManifest {
    target: ImportTarget,
    records: HashMap<AssetKey, ImportRecord>,
}

impl ImportManifest {
    pub fn new(target: ImportTarget) -> Self {
        Self {
            target,
            records: HashMap::new(),
        }
    }

    pub fn target(&self) -> &ImportTarget {
        &self.target
    }

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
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
        let mut manifest = Self::new(file.target);
        for record in file.records {
            manifest.insert_new(record)?;
        }
        Ok(manifest)
    }

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    pub fn to_toml(&self) -> Result<String, AssetRegistryError> {
        let mut records = self
            .records
            .values()
            .cloned()
            .map(canonicalize_record)
            .collect::<Result<Vec<_>, _>>()?;
        records.sort_by(|left, right| {
            left.action
                .primary()
                .source_key()
                .cmp(right.action.primary().source_key())
        });
        Ok(toml::to_string(&ManifestFile {
            schema: IMPORT_MANIFEST_SCHEMA,
            target: self.target.clone(),
            records,
        })?)
    }

    pub fn upsert(
        &mut self,
        record: ImportRecord,
    ) -> Result<Option<ImportRecord>, AssetRegistryError> {
        let record = canonicalize_record(record)?;
        self.validate_record(&record)?;
        let key = record.action.primary().source_key().clone();
        // A move rekeys the registry entry and leaves the source's last import
        // under the old path, where it still answers for what the asset last
        // produced. The next import of that primary asset supersedes it.
        let primary = record.action.primary().asset_id();
        let moved: Vec<AssetKey> = self
            .records
            .iter()
            .filter(|(other, existing)| {
                **other != key && existing.action.primary().asset_id() == primary
            })
            .map(|(other, _)| other.clone())
            .collect();
        let mut replacing = moved.clone();
        replacing.push(key.clone());
        self.validate_output_ownership(&record, &replacing)?;
        let superseded = moved
            .iter()
            .filter_map(|other| self.records.remove(other))
            .last();
        Ok(self.records.insert(key, record).or(superseded))
    }

    pub fn remove_source(&mut self, source_key: &AssetKey) -> Option<ImportRecord> {
        self.records.remove(source_key)
    }

    pub fn get(&self, source_key: &AssetKey) -> Option<&ImportRecord> {
        self.records.get(source_key)
    }

    pub fn matches_action(&self, action: &ImportActionIdentity) -> bool {
        self.get(action.primary().source_key())
            .is_some_and(|record| record.action == *action)
    }

    pub fn record_for_output(&self, asset_id: AssetId) -> Option<&ImportRecord> {
        self.records.values().find(|record| {
            record
                .outputs
                .iter()
                .any(|output| output.asset_id == asset_id)
        })
    }

    pub fn output(&self, asset_id: AssetId) -> Option<&ManifestOutput> {
        self.record_for_output(asset_id).and_then(|record| {
            record
                .outputs
                .iter()
                .find(|output| output.asset_id == asset_id)
        })
    }

    pub fn dependencies_of(&self, asset_id: AssetId) -> Vec<AssetId> {
        self.output(asset_id)
            .map(|output| output.dependencies.clone())
            .unwrap_or_default()
    }

    pub fn dependents_of(&self, asset_id: AssetId) -> Vec<AssetId> {
        let mut dependents: Vec<AssetId> = self
            .records
            .values()
            .flat_map(|record| record.outputs.iter())
            .filter(|output| output.dependencies.contains(&asset_id))
            .map(|output| output.asset_id)
            .collect();
        normalize_dependencies(&mut dependents);
        dependents
    }

    pub fn dependent_sources_of(&self, asset_id: AssetId) -> Vec<AssetKey> {
        let mut sources: Vec<AssetKey> = self
            .records
            .values()
            .filter(|record| {
                record
                    .outputs
                    .iter()
                    .any(|output| output.dependencies.contains(&asset_id))
            })
            .map(|record| record.action.primary().source_key().clone())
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

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    fn insert_new(&mut self, record: ImportRecord) -> Result<(), AssetRegistryError> {
        let record = canonicalize_record(record)?;
        self.validate_record(&record)?;
        let key = record.action.primary().source_key().clone();
        if self.records.contains_key(&key) {
            return Err(AssetRegistryError::Duplicate(format!(
                "import record for {key}"
            )));
        }
        self.validate_output_ownership(&record, &[])?;
        self.records.insert(key, record);
        Ok(())
    }

    fn validate_record(&self, record: &ImportRecord) -> Result<(), AssetRegistryError> {
        if record.action.target() != &self.target {
            return Err(AssetRegistryError::Import(format!(
                "import record target `{}` does not match manifest target `{}`",
                serde_json::to_string(record.action.target())
                    .expect("import target must serialize"),
                serde_json::to_string(&self.target).expect("import target must serialize")
            )));
        }

        validate_output_identities(record)?;
        let output_ids = record
            .outputs
            .iter()
            .map(|output| output.asset_id)
            .collect::<HashSet<_>>();
        let external_ids = record
            .action
            .asset_dependencies()
            .iter()
            .map(ImportAssetDependency::asset_id)
            .collect::<HashSet<_>>();
        for output in &record.outputs {
            for dependency in &output.dependencies {
                if dependency == &output.asset_id {
                    return Err(AssetRegistryError::Import(format!(
                        "manifest output {} cannot depend on itself",
                        output.asset_id
                    )));
                }
                if !output_ids.contains(dependency) && !external_ids.contains(dependency) {
                    return Err(AssetRegistryError::Import(format!(
                        "manifest output {} depends on undeclared action asset {}",
                        output.asset_id, dependency
                    )));
                }
            }
        }
        Ok(())
    }

    fn validate_output_ownership(
        &self,
        candidate: &ImportRecord,
        replacing: &[AssetKey],
    ) -> Result<(), AssetRegistryError> {
        for (key, record) in &self.records {
            if replacing.contains(key) {
                continue;
            }
            for output in &candidate.outputs {
                for existing in &record.outputs {
                    if existing.asset_id == output.asset_id {
                        return Err(AssetRegistryError::Duplicate(format!(
                            "manifest output {}",
                            output.asset_id
                        )));
                    }
                }
            }
        }
        Ok(())
    }
}

fn validate_output_identities(record: &ImportRecord) -> Result<(), AssetRegistryError> {
    let primary = record.action.primary();
    let primary_outputs = record
        .outputs
        .iter()
        .filter(|output| output.asset_id == primary.asset_id())
        .collect::<Vec<_>>();
    if primary_outputs.len() != 1 {
        return Err(AssetRegistryError::Import(format!(
            "import record must contain exactly one primary output for {}, found {}",
            primary.asset_id(),
            primary_outputs.len()
        )));
    }
    if primary_outputs[0].subasset.is_some() {
        return Err(AssetRegistryError::Import(format!(
            "primary output {} must not declare a subasset fragment",
            primary.asset_id()
        )));
    }

    for output in &record.outputs {
        if output.asset_id == primary.asset_id() {
            continue;
        }
        let fragment = output.subasset.as_deref().ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "non-primary output {} must declare a subasset fragment",
                output.asset_id
            ))
        })?;
        let subasset_key = primary
            .source_key()
            .with_subasset(fragment)
            .map_err(|error| {
                AssetRegistryError::Import(format!(
                    "manifest output {} has invalid subasset fragment `{fragment}`: {error}",
                    output.asset_id
                ))
            })?;
        let canonical_fragment = subasset_key
            .fragment()
            .expect("with_subasset must produce a fragment");
        if canonical_fragment != fragment {
            return Err(AssetRegistryError::Import(format!(
                "manifest output {} subasset fragment `{fragment}` is not canonical",
                output.asset_id
            )));
        }
        let expected = AssetId::subasset(primary.asset_id(), canonical_fragment);
        if output.asset_id != expected {
            return Err(AssetRegistryError::Import(format!(
                "manifest output {} does not match subasset `{fragment}` derived from primary {}",
                output.asset_id,
                primary.asset_id()
            )));
        }
    }
    Ok(())
}

fn canonicalize_record(mut record: ImportRecord) -> Result<ImportRecord, AssetRegistryError> {
    for output in &mut record.outputs {
        if let Some(subasset) = &output.subasset {
            validate_canonical_value("manifest output subasset", subasset)?;
        }
        validate_canonical_value("manifest output type_name", &output.type_name)?;
        normalize_dependencies(&mut output.dependencies);
    }
    record.outputs.sort_by(|left, right| {
        left.asset_id
            .uuid()
            .cmp(&right.asset_id.uuid())
            .then_with(|| left.subasset.cmp(&right.subasset))
            .then_with(|| left.object_sha256.cmp(&right.object_sha256))
    });
    reject_duplicate_asset_ids(
        record.outputs.iter().map(|output| output.asset_id),
        "manifest output",
    )?;
    Ok(record)
}

fn validate_canonical_value(name: &str, value: &str) -> Result<(), AssetRegistryError> {
    if value.is_empty() || value.trim() != value || value.chars().any(char::is_control) {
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
    dependencies.sort_by_key(AssetId::uuid);
    dependencies.dedup();
}

#[cfg(test)]
#[path = "tests/manifest/mod.rs"]
mod tests;
