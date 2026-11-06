use std::path::Path;

use acacia_asset::{ImportRole, ImportTarget};
use serde::{Deserialize, Serialize};

use crate::{Sha256Digest, WorkerInitializationError, is_canonical_token};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeImporterHostRole {
    Client,
    Server,
}

impl NativeImporterHostRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Client => "client",
            Self::Server => "server",
        }
    }

    fn accepts(self, target: &ImportTarget) -> bool {
        match self {
            Self::Client => matches!(target.role(), ImportRole::Editor | ImportRole::Client),
            Self::Server => target.role() == ImportRole::Server,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "NativeImporterArtifactFields",
    into = "NativeImporterArtifactFields"
)]
pub struct NativeImporterArtifact {
    artifact_key: String,
    package: String,
    host_role: NativeImporterHostRole,
    library_path: String,
    sha256: Sha256Digest,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct NativeImporterArtifactFields {
    artifact_key: String,
    package: String,
    host_role: NativeImporterHostRole,
    library_path: String,
    sha256: Sha256Digest,
}

impl NativeImporterArtifact {
    pub fn new(
        artifact_key: impl Into<String>,
        package: impl Into<String>,
        host_role: NativeImporterHostRole,
        library_path: impl Into<String>,
        sha256: Sha256Digest,
    ) -> Result<Self, WorkerInitializationError> {
        let artifact_key = artifact_key.into();
        let package = package.into();
        let library_path = library_path.into();
        if !is_canonical_token(&artifact_key) {
            return Err(WorkerInitializationError::MalformedArtifactKey { artifact_key });
        }
        if !is_canonical_token(&package) {
            return Err(WorkerInitializationError::MalformedNativePackage { package });
        }
        if library_path.is_empty() {
            return Err(WorkerInitializationError::EmptyArtifactPath { artifact_key });
        }
        if library_path.chars().any(char::is_control) {
            return Err(WorkerInitializationError::ArtifactPathContainsControl { artifact_key });
        }
        if !Path::new(&library_path).is_absolute() {
            return Err(WorkerInitializationError::NonAbsoluteArtifactPath {
                artifact_key,
                library_path,
            });
        }
        Ok(Self {
            artifact_key,
            package,
            host_role,
            library_path,
            sha256,
        })
    }

    pub fn artifact_key(&self) -> &str {
        &self.artifact_key
    }

    pub fn package(&self) -> &str {
        &self.package
    }

    pub const fn host_role(&self) -> NativeImporterHostRole {
        self.host_role
    }

    pub fn library_path(&self) -> &str {
        &self.library_path
    }

    pub fn sha256(&self) -> &Sha256Digest {
        &self.sha256
    }
}

impl TryFrom<NativeImporterArtifactFields> for NativeImporterArtifact {
    type Error = WorkerInitializationError;

    fn try_from(fields: NativeImporterArtifactFields) -> Result<Self, Self::Error> {
        Self::new(
            fields.artifact_key,
            fields.package,
            fields.host_role,
            fields.library_path,
            fields.sha256,
        )
    }
}

impl From<NativeImporterArtifact> for NativeImporterArtifactFields {
    fn from(artifact: NativeImporterArtifact) -> Self {
        Self {
            artifact_key: artifact.artifact_key,
            package: artifact.package,
            host_role: artifact.host_role,
            library_path: artifact.library_path,
            sha256: artifact.sha256,
        }
    }
}

pub(crate) fn validate_sorted_artifacts(
    artifacts: &[NativeImporterArtifact],
) -> Result<(), WorkerInitializationError> {
    let mut paths = std::collections::BTreeSet::new();
    let mut provenance = std::collections::BTreeSet::new();
    for artifact in artifacts {
        if !paths.insert(artifact.library_path()) {
            return Err(WorkerInitializationError::DuplicateArtifactPath {
                library_path: artifact.library_path().to_string(),
            });
        }
        if !provenance.insert((artifact.package(), artifact.sha256())) {
            return Err(WorkerInitializationError::DuplicateArtifactProvenance {
                artifact_key: artifact.artifact_key().to_string(),
                package: artifact.package().to_string(),
                sha256: artifact.sha256().clone(),
            });
        }
    }
    for pair in artifacts.windows(2) {
        match pair[0].artifact_key().cmp(pair[1].artifact_key()) {
            std::cmp::Ordering::Less => {}
            std::cmp::Ordering::Equal => {
                return Err(WorkerInitializationError::DuplicateArtifact {
                    artifact_key: pair[0].artifact_key().to_string(),
                });
            }
            std::cmp::Ordering::Greater => {
                return Err(WorkerInitializationError::UnsortedArtifacts {
                    previous: pair[0].artifact_key().to_string(),
                    current: pair[1].artifact_key().to_string(),
                });
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_artifact_roles(
    target: &ImportTarget,
    artifacts: &[NativeImporterArtifact],
) -> Result<(), WorkerInitializationError> {
    for artifact in artifacts {
        if !artifact.host_role().accepts(target) {
            return Err(WorkerInitializationError::ArtifactRoleTargetMismatch {
                artifact_key: artifact.artifact_key().to_string(),
                host_role: artifact.host_role().as_str(),
                target_role: target.role().as_str(),
            });
        }
    }
    Ok(())
}
