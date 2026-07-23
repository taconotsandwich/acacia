use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::importer::Importer;
use crate::{AssetKey, AssetRegistryError, ImportTarget, ImporterSettings};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportValidateSettingsRequest {
    pub settings: ImporterSettings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportAnalyzeRequest {
    pub source_path: String,
    pub asset_dir: String,
    pub settings: ImporterSettings,
    pub target: ImportTarget,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ImportAnalysisFields", into = "ImportAnalysisFields")]
pub struct ImportAnalysis {
    fingerprint_inputs: Vec<PathBuf>,
    claimed_sources: Vec<PathBuf>,
    external_asset_dependencies: Vec<AssetId>,
    identity_salt: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImportAnalysisFields {
    fingerprint_inputs: Vec<PathBuf>,
    claimed_sources: Vec<PathBuf>,
    external_asset_dependencies: Vec<AssetId>,
    identity_salt: String,
}

impl ImportAnalysis {
    pub fn new(identity_salt: impl Into<String>) -> Result<Self, ImportAnalysisError> {
        Self::from_parts(identity_salt.into(), Vec::new(), Vec::new(), Vec::new())
    }

    pub fn with_fingerprint_inputs(
        self,
        fingerprint_inputs: Vec<PathBuf>,
    ) -> Result<Self, ImportAnalysisError> {
        Self::from_parts(
            self.identity_salt,
            fingerprint_inputs,
            self.claimed_sources,
            self.external_asset_dependencies,
        )
    }

    pub fn with_claimed_sources(
        self,
        claimed_sources: Vec<PathBuf>,
    ) -> Result<Self, ImportAnalysisError> {
        Self::from_parts(
            self.identity_salt,
            self.fingerprint_inputs,
            claimed_sources,
            self.external_asset_dependencies,
        )
    }

    pub fn with_external_asset_dependencies(
        self,
        dependencies: Vec<AssetId>,
    ) -> Result<Self, ImportAnalysisError> {
        Self::from_parts(
            self.identity_salt,
            self.fingerprint_inputs,
            self.claimed_sources,
            dependencies,
        )
    }

    pub fn with_identity_salt(
        self,
        identity_salt: impl Into<String>,
    ) -> Result<Self, ImportAnalysisError> {
        Self::from_parts(
            identity_salt.into(),
            self.fingerprint_inputs,
            self.claimed_sources,
            self.external_asset_dependencies,
        )
    }

    pub fn fingerprint_inputs(&self) -> &[PathBuf] {
        &self.fingerprint_inputs
    }

    pub fn claimed_sources(&self) -> &[PathBuf] {
        &self.claimed_sources
    }

    pub fn external_asset_dependencies(&self) -> &[AssetId] {
        &self.external_asset_dependencies
    }

    pub fn identity_salt(&self) -> &str {
        &self.identity_salt
    }

    pub fn validate(&self) -> Result<(), ImportAnalysisError> {
        Self::from_parts(
            self.identity_salt.clone(),
            self.fingerprint_inputs.clone(),
            self.claimed_sources.clone(),
            self.external_asset_dependencies.clone(),
        )
        .map(|_| ())
    }

    fn from_parts(
        identity_salt: String,
        mut fingerprint_inputs: Vec<PathBuf>,
        mut claimed_sources: Vec<PathBuf>,
        mut dependencies: Vec<AssetId>,
    ) -> Result<Self, ImportAnalysisError> {
        if identity_salt.is_empty() {
            return Err(ImportAnalysisError::EmptyIdentitySalt);
        }
        fingerprint_inputs.sort();
        reject_duplicate_paths(&fingerprint_inputs, |path| {
            ImportAnalysisError::DuplicateFingerprintInput { path }
        })?;
        claimed_sources.sort();
        reject_duplicate_paths(&claimed_sources, |path| {
            ImportAnalysisError::DuplicateClaimedSource { path }
        })?;
        dependencies.sort_by_key(|asset_id| asset_id.uuid());
        for pair in dependencies.windows(2) {
            if pair[0] == pair[1] {
                return Err(ImportAnalysisError::DuplicateExternalAssetDependency {
                    asset_id: pair[0],
                });
            }
        }
        Ok(Self {
            fingerprint_inputs,
            claimed_sources,
            external_asset_dependencies: dependencies,
            identity_salt,
        })
    }
}

impl TryFrom<ImportAnalysisFields> for ImportAnalysis {
    type Error = ImportAnalysisError;

    fn try_from(fields: ImportAnalysisFields) -> Result<Self, Self::Error> {
        Self::from_parts(
            fields.identity_salt,
            fields.fingerprint_inputs,
            fields.claimed_sources,
            fields.external_asset_dependencies,
        )
    }
}

impl From<ImportAnalysis> for ImportAnalysisFields {
    fn from(analysis: ImportAnalysis) -> Self {
        Self {
            fingerprint_inputs: analysis.fingerprint_inputs,
            claimed_sources: analysis.claimed_sources,
            external_asset_dependencies: analysis.external_asset_dependencies,
            identity_salt: analysis.identity_salt,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportAnalysisError {
    #[error("import analysis identity salt must not be empty")]
    EmptyIdentitySalt,
    #[error("import analysis declares fingerprint input `{path}` more than once")]
    DuplicateFingerprintInput { path: PathBuf },
    #[error("import analysis claims source `{path}` more than once")]
    DuplicateClaimedSource { path: PathBuf },
    #[error("import analysis declares asset dependency `{asset_id}` more than once")]
    DuplicateExternalAssetDependency { asset_id: AssetId },
}

fn reject_duplicate_paths(
    paths: &[PathBuf],
    error: impl FnOnce(PathBuf) -> ImportAnalysisError + Copy,
) -> Result<(), ImportAnalysisError> {
    for pair in paths.windows(2) {
        if pair[0] == pair[1] {
            return Err(error(pair[0].clone()));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "ImportExecuteRequestFields",
    into = "ImportExecuteRequestFields"
)]
pub struct ImportExecuteRequest {
    pub asset_id: AssetId,
    pub source_path: String,
    pub output_dir: String,
    pub dependencies: Vec<AssetId>,
    pub asset_dir: String,
    pub source_key: AssetKey,
    pub asset_ids_by_path: BTreeMap<AssetKey, AssetId>,
    pub settings: ImporterSettings,
    pub target: ImportTarget,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImportExecuteRequestFields {
    asset_id: AssetId,
    source_path: String,
    output_dir: String,
    dependencies: Vec<AssetId>,
    asset_dir: String,
    source_key: AssetKey,
    asset_ids_by_path: BTreeMap<AssetKey, AssetId>,
    settings: ImporterSettings,
    target: ImportTarget,
}

impl ImportExecuteRequest {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        asset_id: AssetId,
        source_path: impl Into<String>,
        output_dir: impl Into<String>,
        asset_dir: impl Into<String>,
        source_key: AssetKey,
        asset_ids_by_path: BTreeMap<AssetKey, AssetId>,
        settings: ImporterSettings,
        target: ImportTarget,
    ) -> Result<Self, ImportExecuteRequestError> {
        let request = Self {
            asset_id,
            source_path: source_path.into(),
            output_dir: output_dir.into(),
            dependencies: Vec::new(),
            asset_dir: asset_dir.into(),
            source_key,
            asset_ids_by_path,
            settings,
            target,
        };
        request.validate()?;
        Ok(request)
    }

    pub fn validate(&self) -> Result<(), ImportExecuteRequestError> {
        if self.source_path.is_empty() {
            return Err(ImportExecuteRequestError::EmptySourcePath);
        }
        if self.output_dir.is_empty() {
            return Err(ImportExecuteRequestError::EmptyOutputDirectory);
        }
        if self.asset_dir.is_empty() {
            return Err(ImportExecuteRequestError::EmptyAssetDirectory);
        }
        if self.source_key.fragment().is_some() {
            return Err(ImportExecuteRequestError::SourceHasFragment {
                source_key: self.source_key.to_string(),
            });
        }
        match self.asset_ids_by_path.get(&self.source_key) {
            Some(asset_id) if *asset_id == self.asset_id => {}
            Some(asset_id) => {
                return Err(ImportExecuteRequestError::SourceAssetIdMismatch {
                    source_key: self.source_key.to_string(),
                    expected: self.asset_id,
                    actual: *asset_id,
                })
            }
            None => {
                return Err(ImportExecuteRequestError::MissingSourceIdentity {
                    source_key: self.source_key.to_string(),
                })
            }
        }
        Ok(())
    }

    pub fn output_path(&self, asset_id: AssetId) -> String {
        Path::new(&self.output_dir)
            .join(format!("{asset_id}.bin"))
            .to_string_lossy()
            .to_string()
    }

    pub fn subasset_id(&self, fragment: &str) -> Result<AssetId, ImportExecuteRequestError> {
        let key = self.source_key.with_subasset(fragment).map_err(|source| {
            ImportExecuteRequestError::InvalidSubassetFragment {
                fragment: fragment.to_string(),
                source,
            }
        })?;
        let canonical_fragment = key
            .fragment()
            .expect("with_subasset must produce a fragment");
        Ok(AssetId::subasset(self.asset_id, canonical_fragment))
    }

    pub fn resolve_asset_reference(&self, reference: &str) -> Option<AssetId> {
        if let Ok(asset_id) = reference.parse::<AssetId>() {
            return Some(asset_id);
        }

        let key = AssetKey::parse(reference).ok()?;
        self.asset_ids_by_path.get(&key).copied()
    }
}

impl TryFrom<ImportExecuteRequestFields> for ImportExecuteRequest {
    type Error = ImportExecuteRequestError;

    fn try_from(fields: ImportExecuteRequestFields) -> Result<Self, Self::Error> {
        let request = Self {
            asset_id: fields.asset_id,
            source_path: fields.source_path,
            output_dir: fields.output_dir,
            dependencies: fields.dependencies,
            asset_dir: fields.asset_dir,
            source_key: fields.source_key,
            asset_ids_by_path: fields.asset_ids_by_path,
            settings: fields.settings,
            target: fields.target,
        };
        request.validate()?;
        Ok(request)
    }
}

impl From<ImportExecuteRequest> for ImportExecuteRequestFields {
    fn from(request: ImportExecuteRequest) -> Self {
        Self {
            asset_id: request.asset_id,
            source_path: request.source_path,
            output_dir: request.output_dir,
            dependencies: request.dependencies,
            asset_dir: request.asset_dir,
            source_key: request.source_key,
            asset_ids_by_path: request.asset_ids_by_path,
            settings: request.settings,
            target: request.target,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ImportExecuteRequestError {
    #[error("import execute source path must not be empty")]
    EmptySourcePath,
    #[error("import execute output directory must not be empty")]
    EmptyOutputDirectory,
    #[error("import execute asset directory must not be empty")]
    EmptyAssetDirectory,
    #[error("import execute source key `{source_key}` must not contain a fragment")]
    SourceHasFragment { source_key: String },
    #[error("import execute subasset fragment `{fragment}` is invalid: {source}")]
    InvalidSubassetFragment {
        fragment: String,
        source: crate::AssetUriError,
    },
    #[error("import execute asset map is missing source identity `{source_key}`")]
    MissingSourceIdentity { source_key: String },
    #[error("import execute source identity `{source_key}` maps to {actual}, expected {expected}")]
    SourceAssetIdMismatch {
        source_key: String,
        expected: AssetId,
        actual: AssetId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportOutput {
    pub asset_id: AssetId,
    pub subasset: Option<String>,
    pub type_name: String,
    pub output_path: String,
    pub dependencies: Vec<AssetId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportResult {
    pub outputs: Vec<ImportOutput>,
}

impl ImportResult {
    pub fn single(
        asset_id: AssetId,
        type_name: impl Into<String>,
        output_path: impl Into<String>,
        dependencies: Vec<AssetId>,
    ) -> Self {
        Self {
            outputs: vec![ImportOutput {
                asset_id,
                subasset: None,
                type_name: type_name.into(),
                output_path: output_path.into(),
                dependencies,
            }],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "action",
    content = "request",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ImporterRequest {
    ValidateSettings(ImportValidateSettingsRequest),
    Analyze(ImportAnalyzeRequest),
    Execute(ImportExecuteRequest),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "action",
    content = "response",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ImporterResponse {
    SettingsValidated,
    Analyzed(ImportAnalysis),
    Executed(ImportResult),
}

pub fn invoke_importer(
    importer: &dyn Importer,
    request: ImporterRequest,
) -> Result<ImporterResponse, AssetRegistryError> {
    match request {
        ImporterRequest::ValidateSettings(request) => {
            importer.validate_settings(&request)?;
            Ok(ImporterResponse::SettingsValidated)
        }
        ImporterRequest::Analyze(request) => {
            importer.analyze(&request).map(ImporterResponse::Analyzed)
        }
        ImporterRequest::Execute(mut request) => importer
            .execute(&mut request)
            .map(ImporterResponse::Executed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn execute_request(source_id: AssetId, source_path: &str) -> ImportExecuteRequest {
        let source_key = AssetKey::project("assets/source.bin").unwrap();
        let asset_ids_by_path = BTreeMap::from([(source_key.clone(), source_id)]);
        ImportExecuteRequest::new(
            source_id,
            source_path,
            "/tmp/output",
            "/project",
            source_key,
            asset_ids_by_path,
            ImporterSettings::empty(),
            ImportTarget::default(),
        )
        .unwrap()
    }

    #[test]
    fn execute_request_derives_subasset_id_from_source_identity_and_canonical_fragment() {
        let source_id = AssetId::new();
        let request = execute_request(source_id, "/project/assets/source.bin");

        assert_eq!(
            request.subasset_id("material/0.acaciadata").unwrap(),
            AssetId::subasset(source_id, "material/0.acaciadata")
        );
    }

    #[test]
    fn action_roundtrip_preserves_execute_request() {
        let request = ImporterRequest::Execute(execute_request(
            AssetId::new(),
            "/project/assets/source.bin",
        ));
        let encoded = serde_json::to_vec(&request).unwrap();
        let decoded: ImporterRequest = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(decoded, request);
    }

    #[test]
    fn analysis_canonicalizes_all_declared_inputs() {
        let first_dependency = AssetId::new();
        let second_dependency = AssetId::new();
        let analysis = ImportAnalysis::new("algorithm")
            .unwrap()
            .with_fingerprint_inputs(vec![PathBuf::from("z"), PathBuf::from("a")])
            .unwrap()
            .with_claimed_sources(vec![PathBuf::from("secondary"), PathBuf::from("primary")])
            .unwrap()
            .with_external_asset_dependencies(vec![second_dependency, first_dependency])
            .unwrap();

        assert_eq!(
            analysis.fingerprint_inputs(),
            &[PathBuf::from("a"), PathBuf::from("z")]
        );
        assert_eq!(
            analysis.claimed_sources(),
            &[PathBuf::from("primary"), PathBuf::from("secondary")]
        );
        assert!(analysis
            .external_asset_dependencies()
            .windows(2)
            .all(|pair| pair[0].uuid() < pair[1].uuid()));
    }

    #[test]
    fn analysis_rejects_empty_identity_and_duplicate_declarations() {
        assert_eq!(
            ImportAnalysis::new("").unwrap_err(),
            ImportAnalysisError::EmptyIdentitySalt
        );
        assert_eq!(
            ImportAnalysis::new("algorithm")
                .unwrap()
                .with_fingerprint_inputs(vec![PathBuf::from("same"), PathBuf::from("same")])
                .unwrap_err(),
            ImportAnalysisError::DuplicateFingerprintInput {
                path: PathBuf::from("same")
            }
        );
        let dependency = AssetId::new();
        assert_eq!(
            ImportAnalysis::new("algorithm")
                .unwrap()
                .with_external_asset_dependencies(vec![dependency, dependency])
                .unwrap_err(),
            ImportAnalysisError::DuplicateExternalAssetDependency {
                asset_id: dependency
            }
        );
    }

    #[test]
    fn action_rejects_unknown_fields() {
        let encoded = br#"{
            "action":"validate_settings",
            "request":{"settings":{},"unexpected":true}
        }"#;
        assert!(serde_json::from_slice::<ImporterRequest>(encoded).is_err());
    }
}
