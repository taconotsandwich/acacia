use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use super::{path_scope, ImportAnalysis, ImportAnalysisError, ImportAnalyzeRequest, ImportResult};
use crate::{AssetKey, ImportTarget, ImporterSettings};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "ImportExecuteRequestFields",
    into = "ImportExecuteRequestFields"
)]
pub struct ImportExecuteRequest {
    asset_id: AssetId,
    source_key: AssetKey,
    source_path: String,
    output_dir: String,
    asset_root: String,
    fingerprint_inputs: Vec<PathBuf>,
    claimed_sources: Vec<PathBuf>,
    dependencies: Vec<AssetId>,
    resolved_asset_references: BTreeMap<String, AssetId>,
    settings: ImporterSettings,
    target: ImportTarget,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImportExecuteRequestFields {
    asset_id: AssetId,
    source_key: AssetKey,
    source_path: String,
    output_dir: String,
    asset_root: String,
    fingerprint_inputs: Vec<PathBuf>,
    claimed_sources: Vec<PathBuf>,
    dependencies: Vec<AssetId>,
    resolved_asset_references: BTreeMap<String, AssetId>,
    settings: ImporterSettings,
    target: ImportTarget,
}

impl ImportExecuteRequest {
    pub fn from_analysis(
        request: &ImportAnalyzeRequest,
        analysis: &ImportAnalysis,
        output_dir: impl Into<String>,
    ) -> Result<Self, ImportExecuteRequestError> {
        analysis.validate_for(request)?;
        let execute_request = Self {
            asset_id: request.asset_id,
            source_key: request.source_key.clone(),
            source_path: request.source_path.clone(),
            output_dir: output_dir.into(),
            asset_root: request.asset_root.clone(),
            fingerprint_inputs: analysis.fingerprint_inputs.clone(),
            claimed_sources: analysis.claimed_sources.clone(),
            dependencies: analysis.external_asset_dependencies.clone(),
            resolved_asset_references: analysis.resolved_asset_references.clone(),
            settings: request.settings.clone(),
            target: request.target().clone(),
        };
        execute_request.validate()?;
        Ok(execute_request)
    }

    pub fn asset_id(&self) -> AssetId {
        self.asset_id
    }

    pub fn source_key(&self) -> &AssetKey {
        &self.source_key
    }

    pub fn source_path(&self) -> &str {
        &self.source_path
    }

    pub fn output_dir(&self) -> &str {
        &self.output_dir
    }

    pub fn asset_root(&self) -> &str {
        &self.asset_root
    }

    pub fn fingerprint_inputs(&self) -> &[PathBuf] {
        &self.fingerprint_inputs
    }

    pub fn claimed_sources(&self) -> &[PathBuf] {
        &self.claimed_sources
    }

    pub fn dependencies(&self) -> &[AssetId] {
        &self.dependencies
    }

    pub fn resolved_asset_references(&self) -> &BTreeMap<String, AssetId> {
        &self.resolved_asset_references
    }

    pub fn settings(&self) -> &ImporterSettings {
        &self.settings
    }

    pub fn target(&self) -> &ImportTarget {
        &self.target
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
        self.resolved_asset_references.get(reference).copied()
    }

    pub fn validate_result(&self, result: &ImportResult) -> Result<(), ImportExecuteRequestError> {
        let output_ids = result
            .outputs
            .iter()
            .map(|output| output.asset_id)
            .collect::<HashSet<_>>();
        let declared = self.dependencies.iter().copied().collect::<HashSet<_>>();
        for output in &result.outputs {
            for dependency in &output.dependencies {
                if !declared.contains(dependency) && !output_ids.contains(dependency) {
                    return Err(ImportExecuteRequestError::UndeclaredOutputDependency {
                        output_asset_id: output.asset_id,
                        dependency: *dependency,
                    });
                }
            }
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), ImportExecuteRequestError> {
        if self.source_path.is_empty() {
            return Err(ImportExecuteRequestError::EmptySourcePath);
        }
        if self.output_dir.is_empty() {
            return Err(ImportExecuteRequestError::EmptyOutputDirectory);
        }
        if self.asset_root.is_empty() {
            return Err(ImportExecuteRequestError::EmptyAssetRoot);
        }
        let asset_root = Path::new(&self.asset_root);
        path_scope::validate_scoped_path(Path::new(&self.source_path), asset_root).map_err(
            |reason| ImportExecuteRequestError::InvalidSourcePath {
                source_path: PathBuf::from(&self.source_path),
                asset_root: asset_root.to_path_buf(),
                reason,
            },
        )?;
        if self.source_key.fragment().is_some() {
            return Err(ImportExecuteRequestError::SourceHasFragment {
                source_key: self.source_key.to_string(),
            });
        }
        if !paths_are_sorted_and_unique(&self.fingerprint_inputs) {
            return Err(ImportExecuteRequestError::NonCanonicalFingerprintInputs);
        }
        if !paths_are_sorted_and_unique(&self.claimed_sources) {
            return Err(ImportExecuteRequestError::NonCanonicalClaimedSources);
        }
        for path in &self.fingerprint_inputs {
            path_scope::validate_scoped_path(path, asset_root).map_err(|reason| {
                ImportExecuteRequestError::InvalidFilesystemInput {
                    path: path.clone(),
                    asset_root: asset_root.to_path_buf(),
                    reason,
                }
            })?;
        }
        if self
            .claimed_sources
            .iter()
            .any(|path| self.fingerprint_inputs.binary_search(path).is_err())
        {
            return Err(ImportExecuteRequestError::ClaimedSourceNotFingerprinted);
        }
        let declared = self.dependencies.iter().copied().collect::<HashSet<_>>();
        if declared.len() != self.dependencies.len()
            || !self
                .dependencies
                .windows(2)
                .all(|pair| pair[0].uuid() < pair[1].uuid())
        {
            return Err(ImportExecuteRequestError::NonCanonicalDependencies);
        }
        if self
            .resolved_asset_references
            .values()
            .any(|asset_id| !declared.contains(asset_id))
        {
            return Err(ImportExecuteRequestError::ReferenceDependencyNotDeclared);
        }
        Ok(())
    }
}

impl TryFrom<ImportExecuteRequestFields> for ImportExecuteRequest {
    type Error = ImportExecuteRequestError;

    fn try_from(fields: ImportExecuteRequestFields) -> Result<Self, Self::Error> {
        let request = Self {
            asset_id: fields.asset_id,
            source_key: fields.source_key,
            source_path: fields.source_path,
            output_dir: fields.output_dir,
            asset_root: fields.asset_root,
            fingerprint_inputs: fields.fingerprint_inputs,
            claimed_sources: fields.claimed_sources,
            dependencies: fields.dependencies,
            resolved_asset_references: fields.resolved_asset_references,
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
            source_key: request.source_key,
            source_path: request.source_path,
            output_dir: request.output_dir,
            asset_root: request.asset_root,
            fingerprint_inputs: request.fingerprint_inputs,
            claimed_sources: request.claimed_sources,
            dependencies: request.dependencies,
            resolved_asset_references: request.resolved_asset_references,
            settings: request.settings,
            target: request.target,
        }
    }
}

fn paths_are_sorted_and_unique(paths: &[PathBuf]) -> bool {
    paths.windows(2).all(|pair| pair[0] < pair[1])
}

#[derive(Debug, thiserror::Error)]
pub enum ImportExecuteRequestError {
    #[error("import execute source path must not be empty")]
    EmptySourcePath,
    #[error("import execute output directory must not be empty")]
    EmptyOutputDirectory,
    #[error("import execute asset root must not be empty")]
    EmptyAssetRoot,
    #[error(
        "import execute source path `{source_path}` is invalid for asset root `{asset_root}`: {reason}"
    )]
    InvalidSourcePath {
        source_path: PathBuf,
        asset_root: PathBuf,
        reason: &'static str,
    },
    #[error("import execute source key `{source_key}` must not contain a fragment")]
    SourceHasFragment { source_key: String },
    #[error("import execute fingerprint inputs are not sorted and unique")]
    NonCanonicalFingerprintInputs,
    #[error("import execute claimed sources are not sorted and unique")]
    NonCanonicalClaimedSources,
    #[error(
        "import execute filesystem input `{path}` is invalid for asset root `{asset_root}`: {reason}"
    )]
    InvalidFilesystemInput {
        path: PathBuf,
        asset_root: PathBuf,
        reason: &'static str,
    },
    #[error("import execute claimed source is absent from its fingerprint inputs")]
    ClaimedSourceNotFingerprinted,
    #[error("import execute subasset fragment `{fragment}` is invalid: {source}")]
    InvalidSubassetFragment {
        fragment: String,
        source: crate::AssetUriError,
    },
    #[error("import execute dependencies are not sorted and unique")]
    NonCanonicalDependencies,
    #[error("import execute reference resolves to an undeclared dependency")]
    ReferenceDependencyNotDeclared,
    #[error("import output {output_asset_id} depends on undeclared action asset {dependency}")]
    UndeclaredOutputDependency {
        output_asset_id: AssetId,
        dependency: AssetId,
    },
    #[error(transparent)]
    InvalidAnalysis(#[from] ImportAnalysisError),
}
