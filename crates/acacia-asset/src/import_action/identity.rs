use alloc::collections::BTreeSet;

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::{AssetKey, ImportTarget, ImporterSettings, Sha256Digest, hash_bytes};

const ACTION_IDENTITY_DOMAIN: &[u8] = b"acacia.import-action-identity.sha256\0";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ImportPrimaryInputFields", into = "ImportPrimaryInputFields")]
pub struct ImportPrimaryInput {
    asset_id: AssetId,
    source_key: AssetKey,
    content_sha256: Sha256Digest,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImportPrimaryInputFields {
    asset_id: AssetId,
    source_key: AssetKey,
    content_sha256: Sha256Digest,
}

impl ImportPrimaryInput {
    pub fn new(
        asset_id: AssetId,
        source_key: AssetKey,
        content_sha256: Sha256Digest,
    ) -> Result<Self, ImportActionIdentityError> {
        if source_key.scheme() != "project" {
            return Err(ImportActionIdentityError::PrimarySourceNotProject {
                source_key: source_key.to_string(),
            });
        }
        if source_key.fragment().is_some() {
            return Err(ImportActionIdentityError::PrimarySourceHasFragment {
                source_key: source_key.to_string(),
            });
        }
        Ok(Self {
            asset_id,
            source_key,
            content_sha256,
        })
    }

    pub fn asset_id(&self) -> AssetId {
        self.asset_id
    }

    pub fn source_key(&self) -> &AssetKey {
        &self.source_key
    }

    pub fn content_sha256(&self) -> &Sha256Digest {
        &self.content_sha256
    }
}

impl TryFrom<ImportPrimaryInputFields> for ImportPrimaryInput {
    type Error = ImportActionIdentityError;

    fn try_from(fields: ImportPrimaryInputFields) -> Result<Self, Self::Error> {
        Self::new(fields.asset_id, fields.source_key, fields.content_sha256)
    }
}

impl From<ImportPrimaryInput> for ImportPrimaryInputFields {
    fn from(input: ImportPrimaryInput) -> Self {
        Self {
            asset_id: input.asset_id,
            source_key: input.source_key,
            content_sha256: input.content_sha256,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ImportSourceInputFields", into = "ImportSourceInputFields")]
pub struct ImportSourceInput {
    source_key: AssetKey,
    content_sha256: Option<Sha256Digest>,
    claimed: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImportSourceInputFields {
    source_key: AssetKey,
    content_sha256: Option<Sha256Digest>,
    claimed: bool,
}

impl ImportSourceInput {
    pub fn new(
        source_key: AssetKey,
        content_sha256: Option<Sha256Digest>,
        claimed: bool,
    ) -> Result<Self, ImportActionIdentityError> {
        if source_key.scheme() != "project" {
            return Err(ImportActionIdentityError::SourceInputNotProject {
                source_key: source_key.to_string(),
            });
        }
        if source_key.fragment().is_some() {
            return Err(ImportActionIdentityError::SourceInputHasFragment {
                source_key: source_key.to_string(),
            });
        }
        Ok(Self {
            source_key,
            content_sha256,
            claimed,
        })
    }

    pub fn source_key(&self) -> &AssetKey {
        &self.source_key
    }

    pub fn content_sha256(&self) -> Option<&Sha256Digest> {
        self.content_sha256.as_ref()
    }

    pub fn is_claimed(&self) -> bool {
        self.claimed
    }
}

impl TryFrom<ImportSourceInputFields> for ImportSourceInput {
    type Error = ImportActionIdentityError;

    fn try_from(fields: ImportSourceInputFields) -> Result<Self, Self::Error> {
        Self::new(fields.source_key, fields.content_sha256, fields.claimed)
    }
}

impl From<ImportSourceInput> for ImportSourceInputFields {
    fn from(input: ImportSourceInput) -> Self {
        Self {
            source_key: input.source_key,
            content_sha256: input.content_sha256,
            claimed: input.claimed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ImportAssetDependencyFields", into = "ImportAssetDependencyFields")]
pub struct ImportAssetDependency {
    asset_id: AssetId,
    object_sha256: Option<Sha256Digest>,
    references: Vec<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImportAssetDependencyFields {
    asset_id: AssetId,
    object_sha256: Option<Sha256Digest>,
    references: Vec<String>,
}

impl ImportAssetDependency {
    pub fn new(
        asset_id: AssetId,
        object_sha256: Option<Sha256Digest>,
        mut references: Vec<String>,
    ) -> Result<Self, ImportActionIdentityError> {
        for reference in &references {
            validate_canonical_string("asset reference", reference)?;
        }
        references.sort();
        reject_duplicate_strings(&references, |value| {
            ImportActionIdentityError::DuplicateAssetReference { reference: value }
        })?;
        Ok(Self {
            asset_id,
            object_sha256,
            references,
        })
    }

    pub fn asset_id(&self) -> AssetId {
        self.asset_id
    }

    pub fn object_sha256(&self) -> Option<&Sha256Digest> {
        self.object_sha256.as_ref()
    }

    pub fn references(&self) -> &[String] {
        &self.references
    }
}

impl TryFrom<ImportAssetDependencyFields> for ImportAssetDependency {
    type Error = ImportActionIdentityError;

    fn try_from(fields: ImportAssetDependencyFields) -> Result<Self, Self::Error> {
        Self::new(fields.asset_id, fields.object_sha256, fields.references)
    }
}

impl From<ImportAssetDependency> for ImportAssetDependencyFields {
    fn from(dependency: ImportAssetDependency) -> Self {
        Self {
            asset_id: dependency.asset_id,
            object_sha256: dependency.object_sha256,
            references: dependency.references,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ImporterImplementation {
    BuiltIn,
    Managed { assembly_sha256: Sha256Digest },
}

impl ImporterImplementation {
    /// Whether a recorded import produced by `self` satisfies a current
    /// import with `current` without reimporting. Built-in matches built-in;
    /// managed matches any managed assembly digest so rebuilding code at the
    /// same `Version` leaves existing imports current while keeping cache
    /// keys exact.
    pub fn satisfies(&self, current: &Self) -> bool {
        matches!(
            (self, current),
            (Self::BuiltIn, Self::BuiltIn) | (Self::Managed { .. }, Self::Managed { .. })
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ImporterActionIdentityFields", into = "ImporterActionIdentityFields")]
pub struct ImporterActionIdentity {
    importer_id: String,
    algorithm_version: String,
    action_variant: String,
    package_identity: String,
    engine_identity: String,
    implementation: ImporterImplementation,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImporterActionIdentityFields {
    importer_id: String,
    algorithm_version: String,
    action_variant: String,
    package_identity: String,
    engine_identity: String,
    implementation: ImporterImplementation,
}

impl ImporterActionIdentity {
    pub fn new(
        importer_id: impl Into<String>,
        algorithm_version: impl Into<String>,
        action_variant: impl Into<String>,
        package_identity: impl Into<String>,
        engine_identity: impl Into<String>,
        implementation: ImporterImplementation,
    ) -> Result<Self, ImportActionIdentityError> {
        let identity = Self {
            importer_id: importer_id.into(),
            algorithm_version: algorithm_version.into(),
            action_variant: action_variant.into(),
            package_identity: package_identity.into(),
            engine_identity: engine_identity.into(),
            implementation,
        };
        validate_canonical_token("importer id", &identity.importer_id)?;
        validate_canonical_string("algorithm version", &identity.algorithm_version)?;
        validate_canonical_string("action variant", &identity.action_variant)?;
        validate_canonical_token("package identity", &identity.package_identity)?;
        validate_canonical_string("engine identity", &identity.engine_identity)?;
        Ok(identity)
    }

    pub fn importer_id(&self) -> &str {
        &self.importer_id
    }

    pub fn algorithm_version(&self) -> &str {
        &self.algorithm_version
    }

    pub fn action_variant(&self) -> &str {
        &self.action_variant
    }

    pub fn package_identity(&self) -> &str {
        &self.package_identity
    }

    pub fn engine_identity(&self) -> &str {
        &self.engine_identity
    }

    pub fn implementation(&self) -> &ImporterImplementation {
        &self.implementation
    }

    pub fn satisfies(&self, current: &Self) -> bool {
        self.importer_id == current.importer_id
            && self.algorithm_version == current.algorithm_version
            && self.action_variant == current.action_variant
            && self.package_identity == current.package_identity
            && self.engine_identity == current.engine_identity
            && self.implementation.satisfies(&current.implementation)
    }
}

impl TryFrom<ImporterActionIdentityFields> for ImporterActionIdentity {
    type Error = ImportActionIdentityError;

    fn try_from(fields: ImporterActionIdentityFields) -> Result<Self, Self::Error> {
        Self::new(
            fields.importer_id,
            fields.algorithm_version,
            fields.action_variant,
            fields.package_identity,
            fields.engine_identity,
            fields.implementation,
        )
    }
}

impl From<ImporterActionIdentity> for ImporterActionIdentityFields {
    fn from(identity: ImporterActionIdentity) -> Self {
        Self {
            importer_id: identity.importer_id,
            algorithm_version: identity.algorithm_version,
            action_variant: identity.action_variant,
            package_identity: identity.package_identity,
            engine_identity: identity.engine_identity,
            implementation: identity.implementation,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ImportActionIdentityFields", into = "ImportActionIdentityFields")]
pub struct ImportActionIdentity {
    primary: ImportPrimaryInput,
    source_inputs: Vec<ImportSourceInput>,
    asset_dependencies: Vec<ImportAssetDependency>,
    settings: ImporterSettings,
    target: ImportTarget,
    importer: ImporterActionIdentity,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImportActionIdentityFields {
    primary: ImportPrimaryInput,
    source_inputs: Vec<ImportSourceInput>,
    asset_dependencies: Vec<ImportAssetDependency>,
    settings: ImporterSettings,
    target: ImportTarget,
    importer: ImporterActionIdentity,
}

impl ImportActionIdentity {
    pub fn new(
        primary: ImportPrimaryInput,
        mut source_inputs: Vec<ImportSourceInput>,
        mut asset_dependencies: Vec<ImportAssetDependency>,
        settings: ImporterSettings,
        target: ImportTarget,
        importer: ImporterActionIdentity,
    ) -> Result<Self, ImportActionIdentityError> {
        source_inputs.sort_by(|left, right| left.source_key.cmp(&right.source_key));
        for pair in source_inputs.windows(2) {
            if pair[0].source_key == pair[1].source_key {
                return Err(ImportActionIdentityError::DuplicateSourceInput {
                    source_key: pair[0].source_key.to_string(),
                });
            }
        }
        if source_inputs.iter().any(|input| input.source_key == primary.source_key) {
            return Err(ImportActionIdentityError::PrimaryDuplicatedAsSourceInput {
                source_key: primary.source_key.to_string(),
            });
        }

        asset_dependencies.sort_by_key(|dependency| dependency.asset_id.value());
        let mut references = BTreeSet::new();
        for (index, dependency) in asset_dependencies.iter().enumerate() {
            if dependency.asset_id == primary.asset_id {
                return Err(ImportActionIdentityError::SelfDependency {
                    asset_id: dependency.asset_id,
                });
            }
            if index > 0 && asset_dependencies[index - 1].asset_id == dependency.asset_id {
                return Err(ImportActionIdentityError::DuplicateAssetDependency {
                    asset_id: dependency.asset_id,
                });
            }
            for reference in &dependency.references {
                if !references.insert(reference.clone()) {
                    return Err(ImportActionIdentityError::DuplicateAssetReference {
                        reference: reference.clone(),
                    });
                }
            }
        }

        Ok(Self {
            primary,
            source_inputs,
            asset_dependencies,
            settings,
            target,
            importer,
        })
    }

    pub fn primary(&self) -> &ImportPrimaryInput {
        &self.primary
    }

    pub fn source_inputs(&self) -> &[ImportSourceInput] {
        &self.source_inputs
    }

    pub fn asset_dependencies(&self) -> &[ImportAssetDependency] {
        &self.asset_dependencies
    }

    pub fn settings(&self) -> &ImporterSettings {
        &self.settings
    }

    pub fn target(&self) -> &ImportTarget {
        &self.target
    }

    pub fn importer(&self) -> &ImporterActionIdentity {
        &self.importer
    }

    /// Whether a recorded import with identity `self` is still up to date for
    /// `current`. Unlike `==` and `sha256()`, which stay exact so shared cache
    /// entries never collide, a managed importer's recorded action remains
    /// current across assembly rebuilds that keep `Version` and every other
    /// input unchanged.
    pub fn satisfies(&self, current: &Self) -> bool {
        self.primary == current.primary
            && self.source_inputs == current.source_inputs
            && self.asset_dependencies == current.asset_dependencies
            && self.settings == current.settings
            && self.target == current.target
            && self.importer.satisfies(&current.importer)
    }

    pub fn resolve_asset_reference(&self, reference: &str) -> Option<AssetId> {
        self.asset_dependencies
            .iter()
            .find(|dependency| {
                dependency
                    .references
                    .binary_search_by(|candidate| candidate.as_str().cmp(reference))
                    .is_ok()
            })
            .map(|dependency| dependency.asset_id)
    }

    pub fn canonical_json(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("validated import action identity must serialize")
    }

    pub fn sha256(&self) -> Sha256Digest {
        let canonical = self.canonical_json();
        let mut material = Vec::with_capacity(ACTION_IDENTITY_DOMAIN.len() + canonical.len());
        material.extend_from_slice(ACTION_IDENTITY_DOMAIN);
        material.extend_from_slice(&canonical);
        hash_bytes(&material)
    }
}

impl TryFrom<ImportActionIdentityFields> for ImportActionIdentity {
    type Error = ImportActionIdentityError;

    fn try_from(fields: ImportActionIdentityFields) -> Result<Self, Self::Error> {
        Self::new(
            fields.primary,
            fields.source_inputs,
            fields.asset_dependencies,
            fields.settings,
            fields.target,
            fields.importer,
        )
    }
}

impl From<ImportActionIdentity> for ImportActionIdentityFields {
    fn from(identity: ImportActionIdentity) -> Self {
        Self {
            primary: identity.primary,
            source_inputs: identity.source_inputs,
            asset_dependencies: identity.asset_dependencies,
            settings: identity.settings,
            target: identity.target,
            importer: identity.importer,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportActionIdentityError {
    #[error("primary source `{source_key}` must use the project scheme")]
    PrimarySourceNotProject { source_key: String },
    #[error("primary source `{source_key}` must not contain a fragment")]
    PrimarySourceHasFragment { source_key: String },
    #[error("additional source input `{source_key}` must not contain a fragment")]
    SourceInputHasFragment { source_key: String },
    #[error("additional source input `{source_key}` must use the project scheme")]
    SourceInputNotProject { source_key: String },
    #[error("primary source `{source_key}` must not also be an additional source input")]
    PrimaryDuplicatedAsSourceInput { source_key: String },
    #[error("additional source input `{source_key}` is declared more than once")]
    DuplicateSourceInput { source_key: String },
    #[error("asset dependency `{asset_id}` is declared more than once")]
    DuplicateAssetDependency { asset_id: AssetId },
    #[error("primary asset `{asset_id}` cannot depend on itself")]
    SelfDependency { asset_id: AssetId },
    #[error("asset reference `{reference}` is declared more than once")]
    DuplicateAssetReference { reference: String },
    #[error("{field} must be nonempty and canonical")]
    NonCanonicalString { field: &'static str },
    #[error("{field} must be a canonical identifier token")]
    NonCanonicalToken { field: &'static str },
}

fn validate_canonical_string(field: &'static str, value: &str) -> Result<(), ImportActionIdentityError> {
    if value.is_empty() || value.trim() != value || value.chars().any(char::is_control) {
        return Err(ImportActionIdentityError::NonCanonicalString { field });
    }
    Ok(())
}

fn validate_canonical_token(field: &'static str, value: &str) -> Result<(), ImportActionIdentityError> {
    if value.is_empty()
        || !value.is_ascii()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.' | b':'))
    {
        return Err(ImportActionIdentityError::NonCanonicalToken { field });
    }
    Ok(())
}

fn reject_duplicate_strings(
    strings: &[String],
    error: impl FnOnce(String) -> ImportActionIdentityError + Copy,
) -> Result<(), ImportActionIdentityError> {
    for pair in strings.windows(2) {
        if pair[0] == pair[1] {
            return Err(error(pair[0].clone()));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/import_action/identity/mod.rs"]
mod tests;
