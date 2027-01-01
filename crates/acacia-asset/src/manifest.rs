use alloc::collections::BTreeMap;
use std::collections::{HashMap, HashSet};

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    AssetKey, ImportActionIdentity, ImportAssetDependency, ImportTarget, Sha256Digest, error::AssetRegistryError,
};

pub const IMPORT_MANIFEST_SCHEMA: u32 = 0;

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
    /// Assets the output names without depending on them: no import order,
    /// no content pin and no load. Two outputs may reference each other, and
    /// an id may name no asset.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<AssetId>,
}

impl ManifestOutput {
    /// Whether the output depends on or references `asset_id`.
    fn names(&self, asset_id: AssetId) -> bool {
        self.dependencies.contains(&asset_id) || self.references.contains(&asset_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportRecord {
    pub action: ImportActionIdentity,
    pub outputs: Vec<ManifestOutput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompiledArtifactRef {
    pub object_sha256: Sha256Digest,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<AssetId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CompiledOutputState {
    Ready {
        object_sha256: Sha256Digest,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        dependencies: Vec<AssetId>,
        input_sha256: Sha256Digest,
    },
    BuildOnly {
        input_sha256: Sha256Digest,
    },
    Failed {
        source_path: String,
        message: String,
        input_sha256: Sha256Digest,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last_good: Option<CompiledArtifactRef>,
    },
}

impl CompiledOutputState {
    pub(crate) fn object_sha256(&self) -> Option<&Sha256Digest> {
        match self {
            Self::Ready { object_sha256, .. } => Some(object_sha256),
            Self::Failed {
                last_good: Some(last_good),
                ..
            } => Some(&last_good.object_sha256),
            Self::BuildOnly { .. } | Self::Failed { last_good: None, .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompiledOutput {
    pub asset_id: AssetId,
    pub type_name: String,
    pub state: CompiledOutputState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompiledShaderLibrary {
    pub object_sha256: Sha256Digest,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub backends: Vec<String>,
    pub compilation_stamp: Sha256Digest,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    compiled_outputs: Vec<CompiledOutput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shader_library: Option<CompiledShaderLibrary>,
}

#[derive(Debug, Clone)]
pub struct ImportManifest {
    target: ImportTarget,
    records: HashMap<AssetKey, ImportRecord>,
    compiled_outputs: BTreeMap<Uuid, CompiledOutput>,
    shader_library: Option<CompiledShaderLibrary>,
}

impl ImportManifest {
    pub fn new(target: ImportTarget) -> Self {
        Self {
            target,
            records: HashMap::new(),
            compiled_outputs: BTreeMap::new(),
            shader_library: None,
        }
    }

    pub fn target(&self) -> &ImportTarget {
        &self.target
    }

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    pub fn from_toml(source: &str) -> Result<Self, AssetRegistryError> {
        let file = match toml::from_str::<ManifestFile>(source) {
            Ok(file) => file,
            // The fields of another schema may not parse: its version is the
            // error to report then.
            Err(error) => {
                let other: ManifestSchema = toml::from_str(source).map_err(AssetRegistryError::from_toml_de)?;
                require_manifest_schema(other.schema)?;
                return Err(AssetRegistryError::from_toml_de(error));
            }
        };
        require_manifest_schema(file.schema)?;
        let mut manifest = Self::new(file.target);
        for record in file.records {
            manifest.insert_new(record)?;
        }
        manifest.set_compiled_outputs(file.compiled_outputs, file.shader_library)?;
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
        let compiled_outputs = self.compiled_outputs.values().cloned().collect();
        let shader_library = self.shader_library.clone();
        toml::to_string(&ManifestFile {
            schema: IMPORT_MANIFEST_SCHEMA,
            target: self.target.clone(),
            records,
            compiled_outputs,
            shader_library,
        })
        .map_err(AssetRegistryError::from_toml_ser)
    }

    pub fn upsert(&mut self, record: ImportRecord) -> Result<Option<ImportRecord>, AssetRegistryError> {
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
            .filter(|(other, existing)| **other != key && existing.action.primary().asset_id() == primary)
            .map(|(other, _)| other.clone())
            .collect();
        let mut replacing = moved.clone();
        replacing.push(key.clone());
        self.validate_output_ownership(&record, &replacing)?;
        let next_ids: HashSet<AssetId> = record.outputs.iter().map(|output| output.asset_id).collect();
        let mut superseded = None;
        for other in &moved {
            if let Some(removed) = self.records.remove(other) {
                self.prune_compiled_outputs(&removed, Some(&next_ids));
                superseded = Some(removed);
            }
        }
        let replaced = self.records.insert(key, record);
        if let Some(removed) = &replaced {
            self.prune_compiled_outputs(removed, Some(&next_ids));
        }
        Ok(replaced.or(superseded))
    }

    pub fn remove_source(&mut self, source_key: &AssetKey) -> Option<ImportRecord> {
        let removed = self.records.remove(source_key)?;
        self.prune_compiled_outputs(&removed, None);
        Some(removed)
    }

    pub fn compiled_output(&self, asset_id: AssetId) -> Option<&CompiledOutput> {
        self.compiled_outputs.get(&asset_id.value())
    }

    pub fn compiled_outputs(&self) -> impl Iterator<Item = &CompiledOutput> {
        self.compiled_outputs.values()
    }

    pub fn set_compiled_outputs(
        &mut self,
        outputs: Vec<CompiledOutput>,
        shader_library: Option<CompiledShaderLibrary>,
    ) -> Result<(), AssetRegistryError> {
        let mut validated = BTreeMap::new();
        for compiled in outputs {
            let compiled = canonicalize_compiled_output(compiled)?;
            if self.output(compiled.asset_id).is_none() {
                return Err(AssetRegistryError::Import(format!(
                    "compiled output {} does not match any manifest output",
                    compiled.asset_id
                )));
            }
            let key = compiled.asset_id.value();
            if validated.contains_key(&key) {
                return Err(AssetRegistryError::Duplicate(format!(
                    "compiled output {}",
                    compiled.asset_id
                )));
            }
            validated.insert(key, compiled);
        }
        let validated_library = shader_library.map(canonicalize_shader_library).transpose()?;
        self.compiled_outputs = validated;
        self.shader_library = validated_library;
        Ok(())
    }

    pub fn shader_library(&self) -> Option<&CompiledShaderLibrary> {
        self.shader_library.as_ref()
    }

    pub fn published_outputs(&self) -> Vec<ManifestOutput> {
        let mut outputs: Vec<ManifestOutput> = self
            .records
            .values()
            .flat_map(|record| record.outputs.iter())
            .filter_map(|raw| self.publish_output(raw))
            .collect();
        outputs.sort_by_key(|output| output.asset_id.value());
        outputs
    }

    pub fn published_output(&self, asset_id: AssetId) -> Option<ManifestOutput> {
        let raw = self.output(asset_id)?;
        self.publish_output(raw)
    }

    pub fn is_build_only(&self, asset_id: AssetId) -> bool {
        matches!(
            self.compiled_output(asset_id),
            Some(CompiledOutput {
                state: CompiledOutputState::BuildOnly { .. },
                ..
            })
        )
    }

    fn publish_output(&self, raw: &ManifestOutput) -> Option<ManifestOutput> {
        let Some(compiled) = self.compiled_output(raw.asset_id) else {
            return Some(raw.clone());
        };
        match &compiled.state {
            CompiledOutputState::Ready {
                object_sha256,
                dependencies,
                ..
            } => Some(ManifestOutput {
                asset_id: raw.asset_id,
                subasset: raw.subasset.clone(),
                type_name: compiled.type_name.clone(),
                object_sha256: object_sha256.clone(),
                dependencies: dependencies.clone(),
                references: raw.references.clone(),
            }),
            CompiledOutputState::Failed {
                last_good: Some(last_good),
                ..
            } => Some(ManifestOutput {
                asset_id: raw.asset_id,
                subasset: raw.subasset.clone(),
                type_name: compiled.type_name.clone(),
                object_sha256: last_good.object_sha256.clone(),
                dependencies: last_good.dependencies.clone(),
                references: raw.references.clone(),
            }),
            CompiledOutputState::BuildOnly { .. } | CompiledOutputState::Failed { last_good: None, .. } => None,
        }
    }

    fn prune_compiled_outputs(&mut self, removed: &ImportRecord, retained: Option<&HashSet<AssetId>>) {
        for output in &removed.outputs {
            if retained.is_none_or(|kept| !kept.contains(&output.asset_id)) {
                self.compiled_outputs.remove(&output.asset_id.value());
            }
        }
    }

    pub(crate) fn has_compiled_state(&self) -> bool {
        !self.compiled_outputs.is_empty() || self.shader_library.is_some()
    }

    pub(crate) fn has_same_compiled_state(&self, other: &Self) -> bool {
        self.compiled_outputs == other.compiled_outputs && self.shader_library == other.shader_library
    }

    pub fn get(&self, source_key: &AssetKey) -> Option<&ImportRecord> {
        self.records.get(source_key)
    }

    pub fn matches_action(&self, action: &ImportActionIdentity) -> bool {
        self.get(action.primary().source_key())
            .is_some_and(|record| record.action.satisfies(action))
    }

    pub fn record_for_output(&self, asset_id: AssetId) -> Option<&ImportRecord> {
        self.records
            .values()
            .find(|record| record.outputs.iter().any(|output| output.asset_id == asset_id))
    }

    pub fn output(&self, asset_id: AssetId) -> Option<&ManifestOutput> {
        self.record_for_output(asset_id)
            .and_then(|record| record.outputs.iter().find(|output| output.asset_id == asset_id))
    }

    pub fn dependencies_of(&self, asset_id: AssetId) -> Vec<AssetId> {
        self.output(asset_id)
            .map(|output| output.dependencies.clone())
            .unwrap_or_default()
    }

    pub fn dependents_of(&self, asset_id: AssetId) -> Vec<AssetId> {
        let mut dependents = Vec::new();
        for record in self.records.values() {
            let mut matched_output = false;
            for output in &record.outputs {
                if output.names(asset_id) {
                    dependents.push(output.asset_id);
                    matched_output = true;
                }
            }
            if !matched_output
                && record
                    .action
                    .asset_dependencies()
                    .iter()
                    .any(|dep| dep.asset_id() == asset_id)
            {
                dependents.push(record.action.primary().asset_id());
            }
        }
        normalize_dependencies(&mut dependents);
        dependents
    }

    pub fn dependent_sources_of(&self, asset_id: AssetId) -> Vec<AssetKey> {
        let mut sources: Vec<AssetKey> = self
            .records
            .values()
            .filter(|record| {
                record.outputs.iter().any(|output| output.names(asset_id))
                    || record
                        .action
                        .asset_dependencies()
                        .iter()
                        .any(|dep| dep.asset_id() == asset_id)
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
            return Err(AssetRegistryError::Duplicate(format!("import record for {key}")));
        }
        self.validate_output_ownership(&record, &[])?;
        self.records.insert(key, record);
        Ok(())
    }

    fn validate_record(&self, record: &ImportRecord) -> Result<(), AssetRegistryError> {
        if record.action.target() != &self.target {
            return Err(AssetRegistryError::Import(format!(
                "import record target `{}` does not match manifest target `{}`",
                serde_json::to_string(record.action.target()).expect("import target must serialize"),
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

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn require_manifest_schema(schema: u32) -> Result<(), AssetRegistryError> {
    if schema == IMPORT_MANIFEST_SCHEMA {
        return Ok(());
    }
    Err(AssetRegistryError::UnsupportedSchema {
        kind: "import manifest",
        version: schema,
        expected: IMPORT_MANIFEST_SCHEMA,
    })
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
        let subasset_key = primary.source_key().with_subasset(fragment).map_err(|error| {
            AssetRegistryError::Import(format!(
                "manifest output {} has invalid subasset fragment `{fragment}`: {error}",
                output.asset_id
            ))
        })?;
        let canonical_fragment = subasset_key.fragment().expect("with_subasset must produce a fragment");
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
        normalize_dependencies(&mut output.references);
    }
    record.outputs.sort_by(|left, right| {
        left.asset_id
            .value()
            .cmp(&right.asset_id.value())
            .then_with(|| left.subasset.cmp(&right.subasset))
            .then_with(|| left.object_sha256.cmp(&right.object_sha256))
    });
    reject_duplicate_asset_ids(record.outputs.iter().map(|output| output.asset_id), "manifest output")?;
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

fn reject_duplicate_asset_ids(ids: impl IntoIterator<Item = AssetId>, name: &str) -> Result<(), AssetRegistryError> {
    let mut ids: Vec<AssetId> = ids.into_iter().collect();
    let original_len = ids.len();
    normalize_dependencies(&mut ids);
    if ids.len() != original_len {
        return Err(AssetRegistryError::Duplicate(name.to_string()));
    }
    Ok(())
}

fn canonicalize_compiled_output(mut output: CompiledOutput) -> Result<CompiledOutput, AssetRegistryError> {
    validate_canonical_value("compiled output type_name", &output.type_name)?;
    match &mut output.state {
        CompiledOutputState::Ready { dependencies, .. } => {
            normalize_dependencies(dependencies);
            reject_self_dependency(output.asset_id, dependencies, "compiled output")?;
        }
        CompiledOutputState::BuildOnly { .. } => {}
        CompiledOutputState::Failed {
            source_path,
            message,
            last_good,
            ..
        } => {
            validate_canonical_value("compiled output source_path", source_path)?;
            if message.trim().is_empty() {
                return Err(AssetRegistryError::Import(
                    "compiled output message must be nonempty".to_owned(),
                ));
            }
            if let Some(last_good) = last_good {
                normalize_dependencies(&mut last_good.dependencies);
                reject_self_dependency(output.asset_id, &last_good.dependencies, "compiled output")?;
            }
        }
    }
    Ok(output)
}

fn canonicalize_shader_library(
    mut library: CompiledShaderLibrary,
) -> Result<CompiledShaderLibrary, AssetRegistryError> {
    for backend in &library.backends {
        validate_canonical_value("compiled shader library backend", backend)?;
    }
    library.backends.sort();
    library.backends.dedup();
    Ok(library)
}

fn reject_self_dependency(asset_id: AssetId, dependencies: &[AssetId], kind: &str) -> Result<(), AssetRegistryError> {
    if dependencies.contains(&asset_id) {
        return Err(AssetRegistryError::Import(format!(
            "{kind} {asset_id} cannot depend on itself"
        )));
    }
    Ok(())
}

fn normalize_dependencies(dependencies: &mut Vec<AssetId>) {
    dependencies.sort_by_key(AssetId::value);
    dependencies.dedup();
}

#[cfg(test)]
#[path = "tests/manifest/mod.rs"]
mod tests;
