use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use super::{ImportActionIdentity, ImportAssetDependency, ImportSourceInput, ImporterActionIdentity, path_scope};
use crate::{AssetKey, ImportTarget, ImporterSettings};

mod dependencies;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportOutput {
    pub asset_id: AssetId,
    pub subasset: Option<String>,
    pub type_name: String,
    pub output_path: String,
    pub dependencies: Vec<AssetId>,
    /// Assets the output names without depending on them, as
    /// [`crate::ManifestOutput::references`] records them.
    pub references: Vec<AssetId>,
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
                references: Vec::new(),
            }],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ImportExecuteRequestFields", into = "ImportExecuteRequestFields")]
pub struct ImportExecuteRequest {
    identity: ImportActionIdentity,
    source_path: String,
    output_dir: String,
    asset_root: String,
    dependency_objects: HashMap<AssetId, PathBuf>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImportExecuteRequestFields {
    identity: ImportActionIdentity,
    source_path: String,
    output_dir: String,
    asset_root: String,
    dependency_objects: HashMap<AssetId, PathBuf>,
}

impl ImportExecuteRequest {
    pub fn new(
        identity: ImportActionIdentity,
        source_path: impl Into<String>,
        output_dir: impl Into<String>,
        asset_root: impl Into<String>,
    ) -> Result<Self, ImportExecuteRequestError> {
        let request = Self {
            identity,
            source_path: source_path.into(),
            output_dir: output_dir.into(),
            asset_root: asset_root.into(),
            dependency_objects: HashMap::new(),
        };
        request.validate()?;
        Ok(request)
    }

    pub fn identity(&self) -> &ImportActionIdentity {
        &self.identity
    }

    pub fn asset_id(&self) -> AssetId {
        self.identity.primary().asset_id()
    }

    pub fn source_key(&self) -> &AssetKey {
        self.identity.primary().source_key()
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

    pub fn source_inputs(&self) -> &[ImportSourceInput] {
        self.identity.source_inputs()
    }

    pub fn asset_dependencies(&self) -> &[ImportAssetDependency] {
        self.identity.asset_dependencies()
    }

    pub fn settings(&self) -> &ImporterSettings {
        self.identity.settings()
    }

    pub fn target(&self) -> &ImportTarget {
        self.identity.target()
    }

    pub fn importer(&self) -> &ImporterActionIdentity {
        self.identity.importer()
    }

    pub fn output_path(&self, asset_id: AssetId) -> String {
        Path::new(&self.output_dir)
            .join(format!("{asset_id}.acaciadata"))
            .to_string_lossy()
            .to_string()
    }

    pub fn subasset_id(&self, fragment: &str) -> Result<AssetId, ImportExecuteRequestError> {
        let key = self.source_key().with_subasset(fragment).map_err(|source| {
            ImportExecuteRequestError::InvalidSubassetFragment {
                fragment: fragment.to_string(),
                source,
            }
        })?;
        let canonical_fragment = key.fragment().expect("with_subasset must produce a fragment");
        Ok(AssetId::subasset(self.asset_id(), canonical_fragment))
    }

    pub fn resolve_asset_reference(&self, reference: &str) -> Option<AssetId> {
        self.identity.resolve_asset_reference(reference)
    }

    pub fn validate_result(&self, result: &ImportResult) -> Result<(), ImportExecuteRequestError> {
        let output_ids = result
            .outputs
            .iter()
            .map(|output| output.asset_id)
            .collect::<HashSet<_>>();
        let declared = self
            .identity
            .asset_dependencies()
            .iter()
            .map(ImportAssetDependency::asset_id)
            .collect::<HashSet<_>>();
        for output in &result.outputs {
            for dependency in &output.dependencies {
                if dependency == &output.asset_id {
                    return Err(ImportExecuteRequestError::SelfOutputDependency {
                        output_asset_id: output.asset_id,
                    });
                }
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
        self.validate_dependency_objects()?;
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
        path_scope::validate_scoped_path(Path::new(&self.source_path), asset_root).map_err(|reason| {
            ImportExecuteRequestError::InvalidSourcePath {
                source_path: PathBuf::from(&self.source_path),
                asset_root: asset_root.to_path_buf(),
                reason,
            }
        })?;
        Ok(())
    }
}

impl TryFrom<ImportExecuteRequestFields> for ImportExecuteRequest {
    type Error = ImportExecuteRequestError;

    fn try_from(fields: ImportExecuteRequestFields) -> Result<Self, Self::Error> {
        Self::new(
            fields.identity,
            fields.source_path,
            fields.output_dir,
            fields.asset_root,
        )
        .and_then(|request| request.with_dependency_objects(fields.dependency_objects))
    }
}

impl From<ImportExecuteRequest> for ImportExecuteRequestFields {
    fn from(request: ImportExecuteRequest) -> Self {
        Self {
            identity: request.identity,
            source_path: request.source_path,
            output_dir: request.output_dir,
            asset_root: request.asset_root,
            dependency_objects: request.dependency_objects,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ImportExecuteRequestError {
    #[error("import dependency object {asset_id} is invalid: {reason}")]
    InvalidDependencyObject { asset_id: AssetId, reason: &'static str },
    #[error("import execute source path must not be empty")]
    EmptySourcePath,
    #[error("import execute output directory must not be empty")]
    EmptyOutputDirectory,
    #[error("import execute asset root must not be empty")]
    EmptyAssetRoot,
    #[error("import execute source path `{source_path}` is invalid for asset root `{asset_root}`: {reason}")]
    InvalidSourcePath {
        source_path: PathBuf,
        asset_root: PathBuf,
        reason: &'static str,
    },
    #[error("import execute subasset fragment `{fragment}` is invalid: {source}")]
    InvalidSubassetFragment {
        fragment: String,
        source: crate::AssetUriError,
    },
    #[error("import output {output_asset_id} cannot depend on itself")]
    SelfOutputDependency { output_asset_id: AssetId },
    #[error("import output {output_asset_id} depends on undeclared action asset {dependency}")]
    UndeclaredOutputDependency {
        output_asset_id: AssetId,
        dependency: AssetId,
    },
}
