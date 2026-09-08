use alloc::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::importer::Importer;
use crate::{AssetKey, AssetRegistryError, ImportTarget, ImporterSettings};

mod execute;
mod identity;
mod path_scope;
pub use execute::{ImportExecuteRequest, ImportExecuteRequestError, ImportOutput, ImportResult};
pub use identity::{
    ImportActionIdentity, ImportActionIdentityError, ImportAssetDependency, ImportPrimaryInput,
    ImportSourceInput, ImporterActionIdentity, ImporterImplementation,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportValidateSettingsRequest {
    pub settings: ImporterSettings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "ImportAnalyzeRequestFields",
    into = "ImportAnalyzeRequestFields"
)]
pub struct ImportAnalyzeRequest {
    asset_id: AssetId,
    source_key: AssetKey,
    source_path: String,
    asset_root: String,
    settings: ImporterSettings,
    target: ImportTarget,
    asset_ids_by_key: BTreeMap<AssetKey, AssetId>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImportAnalyzeRequestFields {
    asset_id: AssetId,
    source_key: AssetKey,
    source_path: String,
    asset_root: String,
    settings: ImporterSettings,
    target: ImportTarget,
    asset_ids_by_key: BTreeMap<AssetKey, AssetId>,
}

impl ImportAnalyzeRequest {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        asset_id: AssetId,
        source_key: AssetKey,
        source_path: impl Into<String>,
        asset_root: impl Into<String>,
        settings: ImporterSettings,
        target: ImportTarget,
        asset_ids_by_key: BTreeMap<AssetKey, AssetId>,
    ) -> Result<Self, ImportAnalyzeRequestError> {
        let request = Self {
            asset_id,
            source_key,
            source_path: source_path.into(),
            asset_root: asset_root.into(),
            settings,
            target,
            asset_ids_by_key,
        };
        request.validate()?;
        Ok(request)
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

    pub fn asset_root(&self) -> &str {
        &self.asset_root
    }

    pub fn settings(&self) -> &ImporterSettings {
        &self.settings
    }

    pub fn target(&self) -> &ImportTarget {
        &self.target
    }

    pub fn asset_ids_by_key(&self) -> &BTreeMap<AssetKey, AssetId> {
        &self.asset_ids_by_key
    }

    pub fn resolve_asset_reference(&self, reference: &str) -> Option<AssetId> {
        if let Ok(asset_id) = reference.parse::<AssetId>() {
            return self
                .asset_ids_by_key
                .values()
                .any(|known| *known == asset_id)
                .then_some(asset_id);
        }
        let key = AssetKey::parse(reference).ok()?;
        let Some(fragment) = key.fragment() else {
            return self.asset_ids_by_key.get(&key).copied();
        };
        let source = reference.split_once('#')?.0;
        let source_key = AssetKey::parse(source).ok()?;
        let source_id = self.asset_ids_by_key.get(&source_key).copied()?;
        Some(AssetId::subasset(source_id, fragment))
    }

    fn validate(&self) -> Result<(), ImportAnalyzeRequestError> {
        if self.source_path.is_empty() {
            return Err(ImportAnalyzeRequestError::EmptySourcePath);
        }
        if self.asset_root.is_empty() {
            return Err(ImportAnalyzeRequestError::EmptyAssetRoot);
        }
        if self.source_key.scheme() != "project" {
            return Err(ImportAnalyzeRequestError::SourceNotProject {
                source_key: self.source_key.to_string(),
            });
        }
        path_scope::validate_scoped_path(Path::new(&self.source_path), Path::new(&self.asset_root))
            .map_err(|reason| ImportAnalyzeRequestError::InvalidSourcePath {
                source_path: PathBuf::from(&self.source_path),
                asset_root: PathBuf::from(&self.asset_root),
                reason,
            })?;
        if self.source_key.fragment().is_some() {
            return Err(ImportAnalyzeRequestError::SourceHasFragment {
                source_key: self.source_key.to_string(),
            });
        }
        match self.asset_ids_by_key.get(&self.source_key) {
            Some(asset_id) if *asset_id == self.asset_id => Ok(()),
            Some(asset_id) => Err(ImportAnalyzeRequestError::SourceAssetIdMismatch {
                source_key: self.source_key.to_string(),
                expected: self.asset_id,
                actual: *asset_id,
            }),
            None => Err(ImportAnalyzeRequestError::MissingSourceIdentity {
                source_key: self.source_key.to_string(),
            }),
        }
    }
}

impl TryFrom<ImportAnalyzeRequestFields> for ImportAnalyzeRequest {
    type Error = ImportAnalyzeRequestError;

    fn try_from(fields: ImportAnalyzeRequestFields) -> Result<Self, Self::Error> {
        Self::new(
            fields.asset_id,
            fields.source_key,
            fields.source_path,
            fields.asset_root,
            fields.settings,
            fields.target,
            fields.asset_ids_by_key,
        )
    }
}

impl From<ImportAnalyzeRequest> for ImportAnalyzeRequestFields {
    fn from(request: ImportAnalyzeRequest) -> Self {
        Self {
            asset_id: request.asset_id,
            source_key: request.source_key,
            source_path: request.source_path,
            asset_root: request.asset_root,
            settings: request.settings,
            target: request.target,
            asset_ids_by_key: request.asset_ids_by_key,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportAnalyzeRequestError {
    #[error("import analysis source path must not be empty")]
    EmptySourcePath,
    #[error("import analysis asset root must not be empty")]
    EmptyAssetRoot,
    #[error("import analysis source key `{source_key}` must use the project scheme")]
    SourceNotProject { source_key: String },
    #[error(
        "import analysis source path `{source_path}` is invalid for asset root `{asset_root}`: {reason}"
    )]
    InvalidSourcePath {
        source_path: PathBuf,
        asset_root: PathBuf,
        reason: &'static str,
    },
    #[error("import analysis source key `{source_key}` must not contain a fragment")]
    SourceHasFragment { source_key: String },
    #[error("import analysis asset map is missing source identity `{source_key}`")]
    MissingSourceIdentity { source_key: String },
    #[error(
        "import analysis source identity `{source_key}` maps to {actual}, expected {expected}"
    )]
    SourceAssetIdMismatch {
        source_key: String,
        expected: AssetId,
        actual: AssetId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ImportAnalysisFields", into = "ImportAnalysisFields")]
pub struct ImportAnalysis {
    source_inputs: Vec<PathBuf>,
    claimed_sources: Vec<PathBuf>,
    asset_dependencies: Vec<AssetId>,
    resolved_asset_references: BTreeMap<String, AssetId>,
    action_variant: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImportAnalysisFields {
    source_inputs: Vec<PathBuf>,
    claimed_sources: Vec<PathBuf>,
    asset_dependencies: Vec<AssetId>,
    resolved_asset_references: BTreeMap<String, AssetId>,
    action_variant: String,
}

impl ImportAnalysis {
    pub fn new(action_variant: impl Into<String>) -> Result<Self, ImportAnalysisError> {
        Self::from_parts(
            action_variant.into(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            BTreeMap::new(),
        )
    }

    pub fn with_source_inputs(
        self,
        source_inputs: Vec<PathBuf>,
    ) -> Result<Self, ImportAnalysisError> {
        Self::from_parts(
            self.action_variant,
            source_inputs,
            self.claimed_sources,
            self.asset_dependencies,
            self.resolved_asset_references,
        )
    }

    pub fn with_claimed_sources(
        self,
        claimed_sources: Vec<PathBuf>,
    ) -> Result<Self, ImportAnalysisError> {
        Self::from_parts(
            self.action_variant,
            self.source_inputs,
            claimed_sources,
            self.asset_dependencies,
            self.resolved_asset_references,
        )
    }

    pub fn with_asset_dependencies(
        self,
        dependencies: Vec<AssetId>,
    ) -> Result<Self, ImportAnalysisError> {
        Self::from_parts(
            self.action_variant,
            self.source_inputs,
            self.claimed_sources,
            dependencies,
            self.resolved_asset_references,
        )
    }

    pub fn with_resolved_asset_reference_map(
        self,
        references: BTreeMap<String, AssetId>,
    ) -> Result<Self, ImportAnalysisError> {
        Self::from_parts(
            self.action_variant,
            self.source_inputs,
            self.claimed_sources,
            self.asset_dependencies,
            references,
        )
    }

    pub fn with_resolved_asset_references<I, S>(
        self,
        request: &ImportAnalyzeRequest,
        references: I,
    ) -> Result<Self, ImportAnalysisError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut resolved = self.resolved_asset_references;
        let mut dependencies = self.asset_dependencies;
        for reference in references {
            let reference = reference.into();
            let asset_id = request.resolve_asset_reference(&reference).ok_or_else(|| {
                ImportAnalysisError::UnresolvedAssetReference {
                    reference: reference.clone(),
                }
            })?;
            resolved.insert(reference, asset_id);
            if !dependencies.contains(&asset_id) {
                dependencies.push(asset_id);
            }
        }
        Self::from_parts(
            self.action_variant,
            self.source_inputs,
            self.claimed_sources,
            dependencies,
            resolved,
        )
    }

    pub fn with_action_variant(
        self,
        action_variant: impl Into<String>,
    ) -> Result<Self, ImportAnalysisError> {
        Self::from_parts(
            action_variant.into(),
            self.source_inputs,
            self.claimed_sources,
            self.asset_dependencies,
            self.resolved_asset_references,
        )
    }

    pub fn source_inputs(&self) -> &[PathBuf] {
        &self.source_inputs
    }

    pub fn claimed_sources(&self) -> &[PathBuf] {
        &self.claimed_sources
    }

    pub fn asset_dependencies(&self) -> &[AssetId] {
        &self.asset_dependencies
    }

    pub fn resolved_asset_references(&self) -> &BTreeMap<String, AssetId> {
        &self.resolved_asset_references
    }

    pub fn action_variant(&self) -> &str {
        &self.action_variant
    }

    pub fn validate_for(&self, request: &ImportAnalyzeRequest) -> Result<(), ImportAnalysisError> {
        Self::from_parts(
            self.action_variant.clone(),
            self.source_inputs.clone(),
            self.claimed_sources.clone(),
            self.asset_dependencies.clone(),
            self.resolved_asset_references.clone(),
        )?;
        let asset_root = Path::new(request.asset_root());
        for path in &self.source_inputs {
            path_scope::validate_scoped_path(path, asset_root).map_err(|reason| {
                ImportAnalysisError::InvalidFilesystemInput {
                    path: path.clone(),
                    asset_root: asset_root.to_path_buf(),
                    reason,
                }
            })?;
        }
        for asset_id in &self.asset_dependencies {
            if *asset_id == request.asset_id {
                return Err(ImportAnalysisError::SourceDependsOnItself {
                    asset_id: *asset_id,
                });
            }
            if !request
                .asset_ids_by_key
                .values()
                .any(|known| known == asset_id)
                && !self
                    .resolved_asset_references
                    .values()
                    .any(|resolved| resolved == asset_id)
            {
                return Err(ImportAnalysisError::UnknownAssetDependency {
                    asset_id: *asset_id,
                });
            }
        }
        for (reference, asset_id) in &self.resolved_asset_references {
            match request.resolve_asset_reference(reference) {
                Some(resolved) if resolved == *asset_id => {}
                Some(resolved) => {
                    return Err(ImportAnalysisError::ResolvedReferenceMismatch {
                        reference: reference.clone(),
                        declared: *asset_id,
                        resolved,
                    });
                }
                None => {
                    return Err(ImportAnalysisError::UnresolvedAssetReference {
                        reference: reference.clone(),
                    });
                }
            }
        }
        Ok(())
    }

    fn from_parts(
        action_variant: String,
        mut source_inputs: Vec<PathBuf>,
        mut claimed_sources: Vec<PathBuf>,
        mut dependencies: Vec<AssetId>,
        resolved_asset_references: BTreeMap<String, AssetId>,
    ) -> Result<Self, ImportAnalysisError> {
        if action_variant.is_empty()
            || action_variant.trim() != action_variant
            || action_variant.chars().any(char::is_control)
        {
            return Err(ImportAnalysisError::NonCanonicalActionVariant);
        }
        source_inputs.sort();
        reject_duplicate_paths(&source_inputs, |path| {
            ImportAnalysisError::DuplicateSourceInput { path }
        })?;
        claimed_sources.sort();
        reject_duplicate_paths(&claimed_sources, |path| {
            ImportAnalysisError::DuplicateClaimedSource { path }
        })?;
        for path in &claimed_sources {
            if source_inputs.binary_search(path).is_err() {
                return Err(ImportAnalysisError::ClaimedSourceNotDeclared { path: path.clone() });
            }
        }
        dependencies.sort_by_key(|asset_id| asset_id.uuid());
        for pair in dependencies.windows(2) {
            if pair[0] == pair[1] {
                return Err(ImportAnalysisError::DuplicateAssetDependency { asset_id: pair[0] });
            }
        }
        for (reference, asset_id) in &resolved_asset_references {
            if reference.is_empty() {
                return Err(ImportAnalysisError::EmptyResolvedAssetReference);
            }
            if dependencies
                .binary_search_by_key(&asset_id.uuid(), AssetId::uuid)
                .is_err()
            {
                return Err(ImportAnalysisError::ReferenceDependencyNotDeclared {
                    reference: reference.clone(),
                    asset_id: *asset_id,
                });
            }
        }
        Ok(Self {
            source_inputs,
            claimed_sources,
            asset_dependencies: dependencies,
            resolved_asset_references,
            action_variant,
        })
    }
}

impl TryFrom<ImportAnalysisFields> for ImportAnalysis {
    type Error = ImportAnalysisError;

    fn try_from(fields: ImportAnalysisFields) -> Result<Self, Self::Error> {
        Self::from_parts(
            fields.action_variant,
            fields.source_inputs,
            fields.claimed_sources,
            fields.asset_dependencies,
            fields.resolved_asset_references,
        )
    }
}

impl From<ImportAnalysis> for ImportAnalysisFields {
    fn from(analysis: ImportAnalysis) -> Self {
        Self {
            source_inputs: analysis.source_inputs,
            claimed_sources: analysis.claimed_sources,
            asset_dependencies: analysis.asset_dependencies,
            resolved_asset_references: analysis.resolved_asset_references,
            action_variant: analysis.action_variant,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportAnalysisError {
    #[error("import analysis action variant must be nonempty and canonical")]
    NonCanonicalActionVariant,
    #[error("import analysis declares source input `{path}` more than once")]
    DuplicateSourceInput { path: PathBuf },
    #[error("import analysis claims source `{path}` more than once")]
    DuplicateClaimedSource { path: PathBuf },
    #[error("import analysis claims source `{path}` without declaring it as a source input")]
    ClaimedSourceNotDeclared { path: PathBuf },
    #[error(
        "import analysis filesystem input `{path}` is invalid for asset root `{asset_root}`: {reason}"
    )]
    InvalidFilesystemInput {
        path: PathBuf,
        asset_root: PathBuf,
        reason: &'static str,
    },
    #[error("import analysis declares asset dependency `{asset_id}` more than once")]
    DuplicateAssetDependency { asset_id: AssetId },
    #[error("import analysis source asset `{asset_id}` cannot depend on itself")]
    SourceDependsOnItself { asset_id: AssetId },
    #[error("import analysis declares unknown asset dependency `{asset_id}`")]
    UnknownAssetDependency { asset_id: AssetId },
    #[error("import analysis contains an empty resolved asset reference")]
    EmptyResolvedAssetReference,
    #[error(
        "import analysis resolves `{reference}` to {asset_id} without declaring it as a dependency"
    )]
    ReferenceDependencyNotDeclared {
        reference: String,
        asset_id: AssetId,
    },
    #[error("import analysis could not resolve declared asset reference `{reference}`")]
    UnresolvedAssetReference { reference: String },
    #[error(
        "import analysis declares reference `{reference}` as {declared}, but the project map resolves it to {resolved}"
    )]
    ResolvedReferenceMismatch {
        reference: String,
        declared: AssetId,
        resolved: AssetId,
    },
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
#[allow(clippy::large_enum_variant)]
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
            let analysis = importer.analyze(&request)?;
            analysis.validate_for(&request)?;
            Ok(ImporterResponse::Analyzed(analysis))
        }
        ImporterRequest::Execute(request) => {
            let result = importer.execute(&request, &mut ())?;
            request.validate_result(&result)?;
            Ok(ImporterResponse::Executed(result))
        }
    }
}

#[cfg(test)]
#[path = "tests/import_action/mod.rs"]
mod tests;
