mod framing;

use std::fmt;

use acacia_asset::{ImportTarget, ImporterCatalog, ImporterRequest, ImporterResponse};
use serde::{Deserialize, Serialize};

pub use framing::{
    decode_importer_request, decode_importer_response, encode_importer_request,
    encode_importer_response, read_coordinator_frame, read_worker_frame, read_worker_hello,
    write_coordinator_frame, write_worker_frame, write_worker_hello, FrameError, MAX_FRAME_BYTES,
};

pub const IMPORT_PROTOCOL_IDENTITY: &str = "acacia.import.worker.action";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionToken([u8; 32]);

impl SessionToken {
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    fn matches(&self, other: &Self) -> bool {
        self.0
            .iter()
            .zip(other.0.iter())
            .fold(0_u8, |difference, (left, right)| {
                difference | (left ^ right)
            })
            == 0
    }
}

impl fmt::Debug for SessionToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SessionToken([REDACTED])")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerHello {
    pub session_token: SessionToken,
    pub protocol_identity: String,
    pub pid: u32,
}

impl WorkerHello {
    pub fn new(session_token: SessionToken, pid: u32) -> Self {
        Self {
            session_token,
            protocol_identity: IMPORT_PROTOCOL_IDENTITY.to_string(),
            pid,
        }
    }

    pub fn validate(
        &self,
        expected_token: &SessionToken,
        expected_pid: u32,
    ) -> Result<(), HelloError> {
        if self.protocol_identity != IMPORT_PROTOCOL_IDENTITY {
            return Err(HelloError::ProtocolIdentity {
                actual: self.protocol_identity.clone(),
            });
        }
        if self.pid == 0 || self.pid != expected_pid {
            return Err(HelloError::ProcessId {
                expected: expected_pid,
                actual: self.pid,
            });
        }
        if !self.session_token.matches(expected_token) {
            return Err(HelloError::SessionToken);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HelloError {
    #[error("worker protocol identity `{actual}` does not match the coordinator")]
    ProtocolIdentity { actual: String },
    #[error("worker hello process id {actual} does not match child process {expected}")]
    ProcessId { expected: u32, actual: u32 },
    #[error("worker hello has the wrong session token")]
    SessionToken,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "NativeImporterArtifactFields",
    into = "NativeImporterArtifactFields"
)]
pub struct NativeImporterArtifact {
    artifact_key: String,
    package: String,
    library_path: String,
    sha256: Sha256Digest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Sha256Digest([u8; 32]);

impl Sha256Digest {
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct NativeImporterArtifactFields {
    artifact_key: String,
    package: String,
    library_path: String,
    sha256: Sha256Digest,
}

impl NativeImporterArtifact {
    pub fn new(
        artifact_key: impl Into<String>,
        package: impl Into<String>,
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
            return Err(WorkerInitializationError::MalformedPackage { package });
        }
        if library_path.is_empty() {
            return Err(WorkerInitializationError::EmptyArtifactPath { artifact_key });
        }
        Ok(Self {
            artifact_key,
            package,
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
            library_path: artifact.library_path,
            sha256: artifact.sha256,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "WorkerInitializationFields",
    into = "WorkerInitializationFields"
)]
pub struct WorkerInitialization {
    target: ImportTarget,
    packages: Vec<String>,
    native_importers: Vec<NativeImporterArtifact>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WorkerInitializationFields {
    target: ImportTarget,
    packages: Vec<String>,
    native_importers: Vec<NativeImporterArtifact>,
}

impl WorkerInitialization {
    pub fn new(
        target: ImportTarget,
        packages: Vec<String>,
        native_importers: Vec<NativeImporterArtifact>,
    ) -> Result<Self, WorkerInitializationError> {
        validate_sorted_packages(&packages)?;
        validate_sorted_artifacts(&native_importers)?;
        for artifact in &native_importers {
            if packages
                .binary_search_by(|package| package.as_str().cmp(artifact.package()))
                .is_err()
            {
                return Err(WorkerInitializationError::ArtifactPackageNotEnabled {
                    artifact_key: artifact.artifact_key().to_string(),
                    package: artifact.package().to_string(),
                });
            }
        }
        Ok(Self {
            target,
            packages,
            native_importers,
        })
    }

    pub fn target(&self) -> &ImportTarget {
        &self.target
    }

    pub fn packages(&self) -> &[String] {
        &self.packages
    }

    pub fn native_importers(&self) -> &[NativeImporterArtifact] {
        &self.native_importers
    }
}

impl TryFrom<WorkerInitializationFields> for WorkerInitialization {
    type Error = WorkerInitializationError;

    fn try_from(fields: WorkerInitializationFields) -> Result<Self, Self::Error> {
        Self::new(fields.target, fields.packages, fields.native_importers)
    }
}

impl From<WorkerInitialization> for WorkerInitializationFields {
    fn from(initialization: WorkerInitialization) -> Self {
        Self {
            target: initialization.target,
            packages: initialization.packages,
            native_importers: initialization.native_importers,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkerInitializationError {
    #[error("worker package `{package}` is malformed")]
    MalformedPackage { package: String },
    #[error("worker packages must be strictly sorted; `{previous}` precedes `{current}`")]
    UnsortedPackages { previous: String, current: String },
    #[error("worker package `{package}` is listed more than once")]
    DuplicatePackage { package: String },
    #[error("native importer artifact key `{artifact_key}` is malformed")]
    MalformedArtifactKey { artifact_key: String },
    #[error("native importer artifact `{artifact_key}` has an empty library path")]
    EmptyArtifactPath { artifact_key: String },
    #[error(
        "native importer artifacts must be strictly sorted; `{previous}` precedes `{current}`"
    )]
    UnsortedArtifacts { previous: String, current: String },
    #[error("native importer artifact key `{artifact_key}` is listed more than once")]
    DuplicateArtifact { artifact_key: String },
    #[error("native importer artifact path `{library_path}` is listed more than once")]
    DuplicateArtifactPath { library_path: String },
    #[error("native importer artifact `{artifact_key}` belongs to disabled package `{package}`")]
    ArtifactPackageNotEnabled {
        artifact_key: String,
        package: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImporterInvocation {
    pub request_id: u64,
    pub importer_id: String,
    pub request: ImporterRequest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CoordinatorFrame {
    Initialize(WorkerInitialization),
    Invoke(ImporterInvocation),
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "WorkerReadyFields", into = "WorkerReadyFields")]
pub struct WorkerReady {
    catalog: ImporterCatalog,
    worker_build_identity: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WorkerReadyFields {
    catalog: ImporterCatalog,
    worker_build_identity: String,
}

impl WorkerReady {
    pub fn new(
        catalog: ImporterCatalog,
        worker_build_identity: impl Into<String>,
    ) -> Result<Self, WorkerReadyError> {
        let worker_build_identity = worker_build_identity.into();
        if worker_build_identity.is_empty() {
            return Err(WorkerReadyError::EmptyBuildIdentity);
        }
        catalog
            .validate()
            .map_err(|source| WorkerReadyError::InvalidCatalog { source })?;
        Ok(Self {
            catalog,
            worker_build_identity,
        })
    }

    pub fn catalog(&self) -> &ImporterCatalog {
        &self.catalog
    }

    pub fn worker_build_identity(&self) -> &str {
        &self.worker_build_identity
    }
}

impl TryFrom<WorkerReadyFields> for WorkerReady {
    type Error = WorkerReadyError;

    fn try_from(fields: WorkerReadyFields) -> Result<Self, Self::Error> {
        Self::new(fields.catalog, fields.worker_build_identity)
    }
}

impl From<WorkerReady> for WorkerReadyFields {
    fn from(ready: WorkerReady) -> Self {
        Self {
            catalog: ready.catalog,
            worker_build_identity: ready.worker_build_identity,
        }
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum WorkerReadyError {
    #[error("worker build identity must not be empty")]
    EmptyBuildIdentity,
    #[error("worker importer catalog is invalid: {source}")]
    InvalidCatalog {
        source: acacia_asset::ImporterCatalogError,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImporterFailure {
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ImporterInvocationOutcome {
    Completed(ImporterResponse),
    Failed(ImporterFailure),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImporterCompletion {
    pub request_id: u64,
    pub outcome: ImporterInvocationOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerFatal {
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkerFrame {
    Ready(WorkerReady),
    Completed(ImporterCompletion),
    Fatal(WorkerFatal),
}

pub fn validate_operation_match(
    request: &ImporterRequest,
    response: &ImporterResponse,
) -> Result<(), OperationMismatchError> {
    let matches = matches!(
        (request, response),
        (
            ImporterRequest::ValidateSettings(_),
            ImporterResponse::SettingsValidated
        ) | (ImporterRequest::Analyze(_), ImporterResponse::Analyzed(_))
            | (ImporterRequest::Execute(_), ImporterResponse::Executed(_))
    );
    if matches {
        Ok(())
    } else {
        Err(OperationMismatchError {
            request: operation_name(request),
            response: response_operation_name(response),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("importer request operation `{request}` received `{response}` response")]
pub struct OperationMismatchError {
    pub request: &'static str,
    pub response: &'static str,
}

fn operation_name(request: &ImporterRequest) -> &'static str {
    match request {
        ImporterRequest::ValidateSettings(_) => "validate_settings",
        ImporterRequest::Analyze(_) => "analyze",
        ImporterRequest::Execute(_) => "execute",
    }
}

fn response_operation_name(response: &ImporterResponse) -> &'static str {
    match response {
        ImporterResponse::SettingsValidated => "settings_validated",
        ImporterResponse::Analyzed(_) => "analyzed",
        ImporterResponse::Executed(_) => "executed",
    }
}

fn validate_sorted_packages(packages: &[String]) -> Result<(), WorkerInitializationError> {
    for package in packages {
        if !is_canonical_token(package) {
            return Err(WorkerInitializationError::MalformedPackage {
                package: package.clone(),
            });
        }
    }
    for pair in packages.windows(2) {
        match pair[0].cmp(&pair[1]) {
            std::cmp::Ordering::Less => {}
            std::cmp::Ordering::Equal => {
                return Err(WorkerInitializationError::DuplicatePackage {
                    package: pair[0].clone(),
                })
            }
            std::cmp::Ordering::Greater => {
                return Err(WorkerInitializationError::UnsortedPackages {
                    previous: pair[0].clone(),
                    current: pair[1].clone(),
                })
            }
        }
    }
    Ok(())
}

fn validate_sorted_artifacts(
    artifacts: &[NativeImporterArtifact],
) -> Result<(), WorkerInitializationError> {
    let mut paths = std::collections::BTreeSet::new();
    for artifact in artifacts {
        if !paths.insert(artifact.library_path()) {
            return Err(WorkerInitializationError::DuplicateArtifactPath {
                library_path: artifact.library_path().to_string(),
            });
        }
    }
    for pair in artifacts.windows(2) {
        match pair[0].artifact_key().cmp(pair[1].artifact_key()) {
            std::cmp::Ordering::Less => {}
            std::cmp::Ordering::Equal => {
                return Err(WorkerInitializationError::DuplicateArtifact {
                    artifact_key: pair[0].artifact_key().to_string(),
                })
            }
            std::cmp::Ordering::Greater => {
                return Err(WorkerInitializationError::UnsortedArtifacts {
                    previous: pair[0].artifact_key().to_string(),
                    current: pair[1].artifact_key().to_string(),
                })
            }
        }
    }
    Ok(())
}

fn is_canonical_token(value: &str) -> bool {
    !value.is_empty()
        && value.is_ascii()
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
}

#[cfg(test)]
mod tests;
