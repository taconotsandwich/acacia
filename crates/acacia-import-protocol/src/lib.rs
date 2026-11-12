#![forbid(unsafe_code)]

mod failure;
mod framing;
mod managed;
mod native;
mod provenance;
mod session;

use acacia_asset::{
    AssetKey, ImportProgressUpdate, ImportTarget, ImporterCatalog, ImporterRequest,
    ImporterResponse,
};
use serde::{Deserialize, Serialize};

pub use acacia_asset::Sha256Digest;
pub use failure::{
    ImportFailure, ImportFailureContext, ImportFailureContractError, ImportFailureKind,
    ImportFailureMatchError, ImportFailurePhase, validate_failure_match,
};
pub use framing::{
    FrameError, MAX_FRAME_BYTES, decode_importer_request, decode_importer_response,
    encode_importer_request, encode_importer_response, read_coordinator_frame, read_session_token,
    read_worker_frame, read_worker_hello, write_coordinator_frame, write_session_token,
    write_worker_frame, write_worker_hello,
};
pub use managed::{ManagedImporterAssembly, ManagedImporterRuntime, ManagedImporterRuntimeError};
pub use native::{NativeImporterArtifact, NativeImporterHostRole};
pub use provenance::WorkerCatalogProvenanceError;
pub use session::{HelloError, SessionToken, WorkerHello};

use native::{validate_artifact_roles, validate_sorted_artifacts};

pub const IMPORT_PROTOCOL_IDENTITY: &str = "acacia.import.worker.complete-action";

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
    managed_importers: Option<ManagedImporterRuntime>,
    script_crates: Vec<AssetKey>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WorkerInitializationFields {
    engine_identity: String,
    target: ImportTarget,
    engine_packages: Vec<String>,
    native_importers: Vec<NativeImporterArtifact>,
    managed_importers: Option<ManagedImporterRuntime>,
    script_crates: Vec<AssetKey>,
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
            managed_importers: None,
            script_crates: Vec::new(),
        })
    }

    /// Hosts the importers the given managed assemblies declare, after the
    /// built-in and native ones.
    pub fn with_managed_importers(mut self, runtime: ManagedImporterRuntime) -> Self {
        self.managed_importers = Some(runtime);
        self
    }

    /// Keeps the files inside the project's script crate directories out of
    /// the worker's catalog.
    pub fn with_script_crates(mut self, mut script_crates: Vec<AssetKey>) -> Self {
        script_crates.sort();
        script_crates.dedup();
        self.script_crates = script_crates;
        self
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

    pub fn managed_importers(&self) -> Option<&ManagedImporterRuntime> {
        self.managed_importers.as_ref()
    }

    pub fn script_crates(&self) -> &[AssetKey] {
        &self.script_crates
    }
}

impl TryFrom<WorkerInitializationFields> for WorkerInitialization {
    type Error = WorkerInitializationError;

    fn try_from(fields: WorkerInitializationFields) -> Result<Self, Self::Error> {
        let initialization = Self::new(
            fields.engine_identity,
            fields.target,
            fields.engine_packages,
            fields.native_importers,
        )?
        .with_script_crates(fields.script_crates);
        Ok(match fields.managed_importers {
            Some(runtime) => initialization.with_managed_importers(runtime),
            None => initialization,
        })
    }
}

impl From<WorkerInitialization> for WorkerInitializationFields {
    fn from(initialization: WorkerInitialization) -> Self {
        Self {
            engine_identity: initialization.engine_identity,
            target: initialization.target,
            engine_packages: initialization.engine_packages,
            native_importers: initialization.native_importers,
            managed_importers: initialization.managed_importers,
            script_crates: initialization.script_crates,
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
    #[error("native importer artifacts must be strictly sorted; `{previous}` precedes `{current}`")]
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
    // Boxed, like the invocation: inline, either dwarfs the other frames,
    // and every frame read allocates the enum.
    Initialize(Box<WorkerInitialization>),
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
                });
            }
            std::cmp::Ordering::Greater => {
                return Err(WorkerInitializationError::UnsortedEnginePackages {
                    previous: pair[0].clone(),
                    current: pair[1].clone(),
                });
            }
        }
    }
    Ok(())
}

pub(crate) fn is_canonical_token(value: &str) -> bool {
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
