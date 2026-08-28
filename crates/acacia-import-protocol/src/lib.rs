mod failure;
mod framing;
mod provenance;
mod session;

use std::path::Path;

use acacia_asset::{
    ImportProgressUpdate, ImportRole, ImportTarget, ImporterCatalog, ImporterRequest,
    ImporterResponse,
};
use serde::{Deserialize, Serialize};

pub use acacia_asset::Sha256Digest;
pub use failure::{
    validate_failure_match, ImportFailure, ImportFailureContext, ImportFailureContractError,
    ImportFailureKind, ImportFailureMatchError, ImportFailurePhase,
};
pub use framing::{
    decode_importer_request, decode_importer_response, encode_importer_request,
    encode_importer_response, read_coordinator_frame, read_worker_frame, read_worker_hello,
    write_coordinator_frame, write_worker_frame, write_worker_hello, FrameError, MAX_FRAME_BYTES,
};
pub use provenance::WorkerCatalogProvenanceError;
pub use session::{HelloError, SessionToken, SessionTokenError, WorkerHello};

pub const IMPORT_PROTOCOL_IDENTITY: &str = "acacia.import.worker.complete-action";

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "WorkerInitializationFields",
    into = "WorkerInitializationFields"
)]
pub struct WorkerInitialization {
    engine_identity: String,
    target: ImportTarget,
    engine_packages: Vec<String>,
    native_importers: Vec<NativeImporterArtifact>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WorkerInitializationFields {
    engine_identity: String,
    target: ImportTarget,
    engine_packages: Vec<String>,
    native_importers: Vec<NativeImporterArtifact>,
}

impl WorkerInitialization {
    pub fn new(
        engine_identity: impl Into<String>,
        target: ImportTarget,
        engine_packages: Vec<String>,
        native_importers: Vec<NativeImporterArtifact>,
    ) -> Result<Self, WorkerInitializationError> {
        let engine_identity = engine_identity.into();
        if acacia_asset::validate_engine_identity(&engine_identity).is_err() {
            return Err(WorkerInitializationError::NonCanonicalEngineIdentity);
        }
        validate_sorted_engine_packages(&engine_packages)?;
        validate_sorted_artifacts(&native_importers)?;
        validate_artifact_roles(&target, &native_importers)?;
        Ok(Self {
            engine_identity,
            target,
            engine_packages,
            native_importers,
        })
    }

    pub fn engine_identity(&self) -> &str {
        &self.engine_identity
    }

    pub fn target(&self) -> &ImportTarget {
        &self.target
    }

    pub fn engine_packages(&self) -> &[String] {
        &self.engine_packages
    }

    pub fn native_importers(&self) -> &[NativeImporterArtifact] {
        &self.native_importers
    }
}

impl TryFrom<WorkerInitializationFields> for WorkerInitialization {
    type Error = WorkerInitializationError;

    fn try_from(fields: WorkerInitializationFields) -> Result<Self, Self::Error> {
        Self::new(
            fields.engine_identity,
            fields.target,
            fields.engine_packages,
            fields.native_importers,
        )
    }
}

impl From<WorkerInitialization> for WorkerInitializationFields {
    fn from(initialization: WorkerInitialization) -> Self {
        Self {
            engine_identity: initialization.engine_identity,
            target: initialization.target,
            engine_packages: initialization.engine_packages,
            native_importers: initialization.native_importers,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkerInitializationError {
    #[error("worker engine identity must be nonempty and canonical")]
    NonCanonicalEngineIdentity,
    #[error("worker engine package `{package}` is malformed")]
    MalformedEnginePackage { package: String },
    #[error("worker engine packages must be strictly sorted; `{previous}` precedes `{current}`")]
    UnsortedEnginePackages { previous: String, current: String },
    #[error("worker engine package `{package}` is listed more than once")]
    DuplicateEnginePackage { package: String },
    #[error("native importer package `{package}` is malformed")]
    MalformedNativePackage { package: String },
    #[error("native importer artifact key `{artifact_key}` is malformed")]
    MalformedArtifactKey { artifact_key: String },
    #[error("native importer artifact `{artifact_key}` has an empty library path")]
    EmptyArtifactPath { artifact_key: String },
    #[error("native importer artifact `{artifact_key}` path contains control characters")]
    ArtifactPathContainsControl { artifact_key: String },
    #[error("native importer artifact `{artifact_key}` path `{library_path}` must be absolute")]
    NonAbsoluteArtifactPath {
        artifact_key: String,
        library_path: String,
    },
    #[error(
        "native importer artifacts must be strictly sorted; `{previous}` precedes `{current}`"
    )]
    UnsortedArtifacts { previous: String, current: String },
    #[error("native importer artifact key `{artifact_key}` is listed more than once")]
    DuplicateArtifact { artifact_key: String },
    #[error("native importer artifact path `{library_path}` is listed more than once")]
    DuplicateArtifactPath { library_path: String },
    #[error(
        "native importer artifact `{artifact_key}` duplicates provenance `{package}` at {sha256}"
    )]
    DuplicateArtifactProvenance {
        artifact_key: String,
        package: String,
        sha256: Sha256Digest,
    },
    #[error(
        "native importer artifact `{artifact_key}` host role `{host_role}` does not match target role `{target_role}`"
    )]
    ArtifactRoleTargetMismatch {
        artifact_key: String,
        host_role: &'static str,
        target_role: &'static str,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "ImporterInvocationFields",
    into = "ImporterInvocationFields"
)]
pub struct ImporterInvocation {
    request_id: u64,
    importer_id: String,
    request: ImporterRequest,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImporterInvocationFields {
    request_id: u64,
    importer_id: String,
    request: ImporterRequest,
}

impl ImporterInvocation {
    pub fn new(
        request_id: u64,
        importer_id: impl Into<String>,
        request: ImporterRequest,
    ) -> Result<Self, ImporterInvocationError> {
        if request_id == 0 {
            return Err(ImporterInvocationError::ZeroRequestId);
        }
        let importer_id = importer_id.into();
        if !is_canonical_token(&importer_id) {
            return Err(ImporterInvocationError::MalformedImporterId { importer_id });
        }
        Ok(Self {
            request_id,
            importer_id,
            request,
        })
    }

    pub fn request_id(&self) -> u64 {
        self.request_id
    }

    pub fn importer_id(&self) -> &str {
        &self.importer_id
    }

    pub fn request(&self) -> &ImporterRequest {
        &self.request
    }

    pub fn into_parts(self) -> (u64, String, ImporterRequest) {
        (self.request_id, self.importer_id, self.request)
    }
}

impl TryFrom<ImporterInvocationFields> for ImporterInvocation {
    type Error = ImporterInvocationError;

    fn try_from(fields: ImporterInvocationFields) -> Result<Self, Self::Error> {
        Self::new(fields.request_id, fields.importer_id, fields.request)
    }
}

impl From<ImporterInvocation> for ImporterInvocationFields {
    fn from(invocation: ImporterInvocation) -> Self {
        Self {
            request_id: invocation.request_id,
            importer_id: invocation.importer_id,
            request: invocation.request,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImporterInvocationError {
    #[error("importer invocation request id must be nonzero")]
    ZeroRequestId,
    #[error("importer invocation id `{importer_id}` is malformed")]
    MalformedImporterId { importer_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CoordinatorFrame {
    Initialize(WorkerInitialization),
    // Boxed: an inline invocation dwarfs the other frames, and every frame
    // read allocates the enum.
    Invoke(Box<ImporterInvocation>),
    /// Requests cancellation of the invocation named by `request_id`.
    ///
    /// Naming a different active request is a protocol violation, while naming
    /// the request that just completed is ignored: completion can cross a
    /// cancellation on the two pipes before the coordinator observes it. That
    /// unavoidable race is why cancellation carries an id.
    Cancel {
        /// Identifies the invocation that should stop.
        request_id: u64,
    },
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
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ImporterInvocationOutcome {
    Completed(ImporterResponse),
    Failed(ImportFailure),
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
    /// Reports progress for the invocation currently served by the worker.
    Progress {
        /// Identifies the invocation that produced the update.
        request_id: u64,
        /// Describes the importer's current stage and position.
        update: ImportProgressUpdate,
    },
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

fn validate_sorted_engine_packages(packages: &[String]) -> Result<(), WorkerInitializationError> {
    for package in packages {
        if !is_canonical_token(package) {
            return Err(WorkerInitializationError::MalformedEnginePackage {
                package: package.clone(),
            });
        }
    }
    for pair in packages.windows(2) {
        match pair[0].cmp(&pair[1]) {
            std::cmp::Ordering::Less => {}
            std::cmp::Ordering::Equal => {
                return Err(WorkerInitializationError::DuplicateEnginePackage {
                    package: pair[0].clone(),
                })
            }
            std::cmp::Ordering::Greater => {
                return Err(WorkerInitializationError::UnsortedEnginePackages {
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

fn validate_artifact_roles(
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
#[path = "tests/lib/mod.rs"]
mod tests;
