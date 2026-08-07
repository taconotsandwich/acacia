use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use acacia_asset::{
    ImportAnalyzeRequest, ImportExecuteRequest, ImportTarget, ImportValidateSettingsRequest,
    Importer, ImporterCatalog, ImporterCatalogEntry, ImporterCatalogError, ImporterImplementation,
    ImporterRequest, ImporterResponse,
};
use acacia_dylib::{DylibError, FunctionRegistry};
use acacia_import_protocol::{
    read_coordinator_frame, write_worker_frame, write_worker_hello, CoordinatorFrame, FrameError,
    ImportFailure, ImportFailureContext, ImportFailureKind, ImportFailurePhase, ImporterCompletion,
    ImporterInvocation, ImporterInvocationOutcome, NativeImporterArtifact, SessionToken,
    SessionTokenError, WorkerFatal, WorkerFrame, WorkerHello, WorkerInitialization, WorkerReady,
};

use super::builtins::{self, BuiltinImporterRegistry};
use super::capabilities::{
    validate_engine_package_capabilities, WorkerEnginePackageCapabilityError,
};
use super::executable::WORKER_SESSION_TOKEN_ENV;

pub fn run_stdio() -> Result<(), WorkerProcessError> {
    let session_token = take_session_token()?;
    let executable = std::env::current_exe().map_err(WorkerProcessError::CurrentExecutable)?;
    let worker_build_identity = acacia_asset::hash_file(&executable).map_err(|source| {
        WorkerProcessError::HashExecutable {
            path: executable,
            source,
        }
    })?;
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    serve(
        &mut stdin.lock(),
        &mut stdout.lock(),
        session_token,
        std::process::id(),
        worker_build_identity.to_string(),
    )
}

fn serve(
    reader: &mut impl Read,
    writer: &mut impl Write,
    session_token: SessionToken,
    pid: u32,
    worker_build_identity: String,
) -> Result<(), WorkerProcessError> {
    write_worker_hello(writer, &WorkerHello::new(session_token, pid))?;
    let initialization = match read_coordinator_frame(reader) {
        Ok(CoordinatorFrame::Initialize(initialization)) => initialization,
        Ok(_) => return reject(writer, "worker expected exactly one initialization frame"),
        Err(error) => {
            return reject(
                writer,
                format!("worker could not read initialization frame: {error}"),
            )
        }
    };
    let runtime = match WorkerRuntime::initialize(&initialization) {
        Ok(runtime) => runtime,
        Err(error) => {
            return reject(
                writer,
                format!("worker initialization was rejected: {error}"),
            )
        }
    };
    let ready = match WorkerReady::new(runtime.catalog().clone(), worker_build_identity) {
        Ok(ready) => ready,
        Err(error) => {
            return reject(
                writer,
                format!("worker could not construct its ready frame: {error}"),
            )
        }
    };
    if let Err(error) = ready.validate_catalog_provenance(&initialization) {
        return reject(
            writer,
            format!("worker catalog provenance is invalid: {error}"),
        );
    }
    write_worker_frame(writer, &WorkerFrame::Ready(ready))?;

    let mut last_request_id = None;
    loop {
        let frame = match read_coordinator_frame(reader) {
            Ok(frame) => frame,
            Err(error) => {
                return reject(
                    writer,
                    format!("worker could not read coordinator frame: {error}"),
                )
            }
        };
        match frame {
            CoordinatorFrame::Initialize(_) => {
                return reject(writer, "worker received more than one initialization frame")
            }
            CoordinatorFrame::Shutdown => return Ok(()),
            CoordinatorFrame::Invoke(invocation) => {
                validate_invocation(&invocation, last_request_id)
                    .map_err(|message| WorkerProcessError::InvocationProtocol { message })
                    .or_else(|error| reject(writer, error.to_string()))?;
                let request_id = invocation.request_id();
                let outcome = runtime.invoke(*invocation);
                write_worker_frame(
                    writer,
                    &WorkerFrame::Completed(ImporterCompletion {
                        request_id,
                        outcome,
                    }),
                )?;
                last_request_id = Some(request_id);
            }
        }
    }
}

fn validate_invocation(
    invocation: &ImporterInvocation,
    last_request_id: Option<u64>,
) -> Result<(), String> {
    if let Some(last_request_id) = last_request_id {
        if invocation.request_id() <= last_request_id {
            return Err(format!(
                "request id {} is not greater than previous request id {last_request_id}",
                invocation.request_id()
            ));
        }
    }
    Ok(())
}

fn take_session_token() -> Result<SessionToken, WorkerProcessError> {
    let encoded = std::env::var_os(WORKER_SESSION_TOKEN_ENV)
        .ok_or(WorkerProcessError::MissingSessionToken)?;
    std::env::remove_var(WORKER_SESSION_TOKEN_ENV);
    let encoded = encoded
        .into_string()
        .map_err(|_| WorkerProcessError::NonUtf8SessionToken)?;
    SessionToken::from_hex(&encoded).map_err(WorkerProcessError::InvalidSessionToken)
}

fn reject(writer: &mut impl Write, message: impl Into<String>) -> Result<(), WorkerProcessError> {
    let message = message.into();
    let _ = write_worker_frame(
        writer,
        &WorkerFrame::Fatal(WorkerFatal {
            message: message.clone(),
        }),
    );
    Err(WorkerProcessError::Fatal { message })
}

#[derive(Debug, thiserror::Error)]
pub enum WorkerProcessError {
    #[error("worker session token environment variable is missing")]
    MissingSessionToken,
    #[error("worker session token environment variable is not UTF-8")]
    NonUtf8SessionToken,
    #[error("worker session token is invalid: {0}")]
    InvalidSessionToken(SessionTokenError),
    #[error("failed to locate the running import worker executable: {0}")]
    CurrentExecutable(std::io::Error),
    #[error("failed to hash the running import worker `{path}`: {source}")]
    HashExecutable {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error(transparent)]
    Frame(#[from] FrameError),
    #[error("worker invocation protocol is invalid: {message}")]
    InvocationProtocol { message: String },
    #[error("{message}")]
    Fatal { message: String },
}

pub(super) struct WorkerRuntime {
    target: ImportTarget,
    engine_identity: String,
    importers: Vec<Box<dyn Importer>>,
    importer_indices: HashMap<String, usize>,
    catalog: ImporterCatalog,
    _libraries: FunctionRegistry,
}

impl WorkerRuntime {
    pub(super) fn initialize(
        initialization: &WorkerInitialization,
    ) -> Result<Self, WorkerRuntimeInitializationError> {
        validate_engine_package_capabilities(initialization.engine_packages())?;
        let mut runtime = Self {
            target: initialization.target().clone(),
            engine_identity: initialization.engine_identity().to_string(),
            importers: Vec::new(),
            importer_indices: HashMap::new(),
            catalog: ImporterCatalog::empty(),
            _libraries: FunctionRegistry::new(),
        };
        builtins::register_enabled_importers(&mut runtime, |package| {
            initialization
                .engine_packages()
                .binary_search_by(|candidate| candidate.as_str().cmp(package))
                .is_ok()
        });
        runtime.load_native_importers(initialization.native_importers())?;
        Ok(runtime)
    }

    pub(super) fn catalog(&self) -> &ImporterCatalog {
        &self.catalog
    }

    pub(super) fn invoke(&self, invocation: ImporterInvocation) -> ImporterInvocationOutcome {
        let (_, importer_id, request) = invocation.into_parts();
        let Some(index) = self.importer_indices.get(&importer_id).copied() else {
            return ImporterInvocationOutcome::Failed(self.failure(
                &importer_id,
                &request,
                ImportFailureKind::ImporterUnavailable,
                format!("no importer is registered with id `{importer_id}`"),
            ));
        };
        let entry = self
            .catalog
            .importers()
            .iter()
            .find(|entry| entry.metadata().id == importer_id)
            .expect("runtime importer index and catalog must remain synchronized");
        if let Err(message) = self.validate_request(entry, &request) {
            return ImporterInvocationOutcome::Failed(self.failure(
                &importer_id,
                &request,
                ImportFailureKind::InvalidAction,
                message,
            ));
        }

        let importer = self.importers[index].as_ref();
        match self.dispatch(importer, request) {
            Ok(response) => ImporterInvocationOutcome::Completed(response),
            Err(failure) => ImporterInvocationOutcome::Failed(failure),
        }
    }

    fn register(
        &mut self,
        importer: impl Importer,
        implementation: ImporterImplementation,
    ) -> Result<(), ImporterCatalogError> {
        let candidate =
            ImporterCatalogEntry::from_importer(&importer, implementation, &self.engine_identity)?;
        let importer_id = candidate.metadata().id.clone();
        let mut entries = self.catalog.importers().to_vec();
        entries.push(candidate);
        let catalog = ImporterCatalog::new(entries)?;
        let index = self.importers.len();
        self.importers.push(Box::new(importer));
        self.importer_indices.insert(importer_id, index);
        self.catalog = catalog;
        Ok(())
    }

    fn load_native_importers(
        &mut self,
        artifacts: &[NativeImporterArtifact],
    ) -> Result<(), WorkerRuntimeInitializationError> {
        for artifact in artifacts {
            let library_path = exact_artifact_path(artifact)?;
            let library = self
                ._libraries
                .load_verified(&library_path, artifact.sha256())
                .map_err(|source| WorkerRuntimeInitializationError::LoadPlugin {
                    artifact_key: artifact.artifact_key().to_string(),
                    path: library_path.clone(),
                    source: Box::new(source),
                })?;
            let importers = library
                .native_importers(&self.engine_identity, artifact.package())
                .map_err(|source| WorkerRuntimeInitializationError::LoadPlugin {
                    artifact_key: artifact.artifact_key().to_string(),
                    path: library_path,
                    source: Box::new(source),
                })?
                .ok_or_else(|| WorkerRuntimeInitializationError::MissingCapability {
                    artifact_key: artifact.artifact_key().to_string(),
                })?;
            for importer in importers {
                let importer_id = importer.catalog_entry().metadata().id.clone();
                let implementation = importer.implementation().clone();
                self.register(importer, implementation).map_err(|source| {
                    WorkerRuntimeInitializationError::RegisterImporter {
                        artifact_key: artifact.artifact_key().to_string(),
                        importer_id,
                        source: Box::new(source),
                    }
                })?;
            }
        }
        Ok(())
    }

    fn validate_request(
        &self,
        entry: &ImporterCatalogEntry,
        request: &ImporterRequest,
    ) -> Result<(), String> {
        let settings = match request {
            ImporterRequest::ValidateSettings(request) => &request.settings,
            ImporterRequest::Analyze(request) => request.settings(),
            ImporterRequest::Execute(request) => request.settings(),
        };
        entry
            .settings_schema()
            .validate(settings)
            .map_err(|error| {
                format!(
                    "settings for importer `{}` do not match its catalog schema: {error}",
                    entry.metadata().id
                )
            })?;
        match request {
            ImporterRequest::ValidateSettings(_) => Ok(()),
            ImporterRequest::Analyze(request) => {
                if request.target() != &self.target {
                    return Err(format!(
                        "analysis target {} does not match worker target {}",
                        target_label(request.target()),
                        target_label(&self.target)
                    ));
                }
                Ok(())
            }
            ImporterRequest::Execute(request) => {
                if request.target() != &self.target {
                    return Err(format!(
                        "execution target {} does not match worker target {}",
                        target_label(request.target()),
                        target_label(&self.target)
                    ));
                }
                let identity = request.importer();
                let metadata = entry.metadata();
                if identity.importer_id() != metadata.id
                    || identity.algorithm_version() != metadata.algorithm_version
                    || identity.package_identity() != metadata.package
                    || identity.engine_identity() != entry.engine_identity()
                    || identity.implementation() != entry.implementation()
                {
                    return Err(format!(
                        "action importer provenance does not match worker catalog entry `{}`",
                        metadata.id
                    ));
                }
                Ok(())
            }
        }
    }

    fn dispatch(
        &self,
        importer: &dyn Importer,
        request: ImporterRequest,
    ) -> Result<ImporterResponse, ImportFailure> {
        match request {
            ImporterRequest::ValidateSettings(request) => self.validate_settings(importer, request),
            ImporterRequest::Analyze(request) => self.analyze(importer, request),
            ImporterRequest::Execute(request) => self.execute(importer, request),
        }
    }

    fn validate_settings(
        &self,
        importer: &dyn Importer,
        request: ImportValidateSettingsRequest,
    ) -> Result<ImporterResponse, ImportFailure> {
        importer
            .validate_settings(&request)
            .map(|()| ImporterResponse::SettingsValidated)
            .map_err(|error| {
                self.importer_failure(
                    importer,
                    ImportFailurePhase::Analysis,
                    ImportFailureKind::ImporterRejected,
                    error,
                )
            })
    }

    fn analyze(
        &self,
        importer: &dyn Importer,
        request: ImportAnalyzeRequest,
    ) -> Result<ImporterResponse, ImportFailure> {
        let analysis = importer
            .validate_settings(&ImportValidateSettingsRequest {
                settings: request.settings().clone(),
            })
            .and_then(|()| importer.analyze(&request))
            .map_err(|error| {
                source_failure(
                    &self.target,
                    ImportFailurePhase::Analysis,
                    ImportFailureKind::ImporterRejected,
                    importer.metadata().id,
                    &request,
                    error,
                )
            })?;
        analysis.validate_for(&request).map_err(|error| {
            source_failure(
                &self.target,
                ImportFailurePhase::Analysis,
                ImportFailureKind::InvalidOutput,
                importer.metadata().id,
                &request,
                error,
            )
        })?;
        Ok(ImporterResponse::Analyzed(analysis))
    }

    fn execute(
        &self,
        importer: &dyn Importer,
        request: ImportExecuteRequest,
    ) -> Result<ImporterResponse, ImportFailure> {
        let result = importer.execute(&request).map_err(|error| {
            action_failure(
                &self.target,
                ImportFailureKind::ImporterRejected,
                &request,
                error,
            )
        })?;
        request.validate_result(&result).map_err(|error| {
            action_failure(
                &self.target,
                ImportFailureKind::InvalidOutput,
                &request,
                error,
            )
        })?;
        Ok(ImporterResponse::Executed(result))
    }

    fn importer_failure(
        &self,
        importer: &dyn Importer,
        phase: ImportFailurePhase,
        kind: ImportFailureKind,
        error: impl std::fmt::Display,
    ) -> ImportFailure {
        ImportFailure::new(
            phase,
            kind,
            self.target.clone(),
            ImportFailureContext::Importer {
                importer_id: importer.metadata().id,
            },
            error.to_string(),
        )
        .expect("worker importer failure context must be valid")
    }

    fn failure(
        &self,
        importer_id: &str,
        request: &ImporterRequest,
        kind: ImportFailureKind,
        message: String,
    ) -> ImportFailure {
        let (phase, target, context) = failure_scope(importer_id, request, &self.target);
        ImportFailure::new(phase, kind, target, context, message)
            .expect("validated worker invocation must form a failure context")
    }
}

impl BuiltinImporterRegistry for WorkerRuntime {
    fn register_builtin(&mut self, importer: impl Importer) {
        self.register(importer, ImporterImplementation::BuiltIn)
            .expect("built-in importers must form a valid collision-free catalog");
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum WorkerRuntimeInitializationError {
    #[error(transparent)]
    EnginePackageCapability(#[from] WorkerEnginePackageCapabilityError),
    #[error("native importer artifact `{artifact_key}` path must be absolute: `{path}`")]
    RelativeArtifactPath { artifact_key: String, path: PathBuf },
    #[error(
        "failed to canonicalize native importer artifact `{artifact_key}` at `{path}`: {source}"
    )]
    ResolveArtifact {
        artifact_key: String,
        path: PathBuf,
        source: std::io::Error,
    },
    #[error(
        "native importer artifact `{artifact_key}` path `{path}` is not its canonical path `{canonical}`"
    )]
    NonCanonicalArtifactPath {
        artifact_key: String,
        path: PathBuf,
        canonical: PathBuf,
    },
    #[error("failed to load native importer artifact `{artifact_key}` from `{path}`: {source}")]
    LoadPlugin {
        artifact_key: String,
        path: PathBuf,
        source: Box<DylibError>,
    },
    #[error(
        "native importer artifact `{artifact_key}` does not export the `_acacia_importers` capability"
    )]
    MissingCapability { artifact_key: String },
    #[error(
        "failed to register native importer `{importer_id}` from artifact `{artifact_key}`: {source}"
    )]
    RegisterImporter {
        artifact_key: String,
        importer_id: String,
        // Boxed for the same reason as `LoadPlugin`: this error travels as the
        // `Err` half of the runtime's initialization results.
        source: Box<ImporterCatalogError>,
    },
}

fn exact_artifact_path(
    artifact: &NativeImporterArtifact,
) -> Result<PathBuf, WorkerRuntimeInitializationError> {
    let path = Path::new(artifact.library_path()).to_path_buf();
    if !path.is_absolute() {
        return Err(WorkerRuntimeInitializationError::RelativeArtifactPath {
            artifact_key: artifact.artifact_key().to_string(),
            path,
        });
    }
    let canonical = path.canonicalize().map_err(|source| {
        WorkerRuntimeInitializationError::ResolveArtifact {
            artifact_key: artifact.artifact_key().to_string(),
            path: path.clone(),
            source,
        }
    })?;
    if canonical != path {
        return Err(WorkerRuntimeInitializationError::NonCanonicalArtifactPath {
            artifact_key: artifact.artifact_key().to_string(),
            path,
            canonical,
        });
    }
    Ok(path)
}

fn failure_scope(
    importer_id: &str,
    request: &ImporterRequest,
    worker_target: &ImportTarget,
) -> (ImportFailurePhase, ImportTarget, ImportFailureContext) {
    match request {
        ImporterRequest::ValidateSettings(_) => (
            ImportFailurePhase::Analysis,
            worker_target.clone(),
            ImportFailureContext::Importer {
                importer_id: importer_id.to_string(),
            },
        ),
        ImporterRequest::Analyze(request) => (
            ImportFailurePhase::Analysis,
            worker_target.clone(),
            ImportFailureContext::Source {
                source_path: request.source_path().to_string(),
                source_key: Some(request.source_key().clone()),
                asset_id: Some(request.asset_id()),
                importer_id: Some(importer_id.to_string()),
            },
        ),
        ImporterRequest::Execute(request) => (
            ImportFailurePhase::Execution,
            request.target().clone(),
            ImportFailureContext::Action {
                source_path: request.source_path().to_string(),
                action: Box::new(request.identity().clone()),
            },
        ),
    }
}

fn source_failure(
    target: &ImportTarget,
    phase: ImportFailurePhase,
    kind: ImportFailureKind,
    importer_id: String,
    request: &ImportAnalyzeRequest,
    error: impl std::fmt::Display,
) -> ImportFailure {
    ImportFailure::new(
        phase,
        kind,
        target.clone(),
        ImportFailureContext::Source {
            source_path: request.source_path().to_string(),
            source_key: Some(request.source_key().clone()),
            asset_id: Some(request.asset_id()),
            importer_id: Some(importer_id),
        },
        error.to_string(),
    )
    .expect("worker analysis failure context must be valid")
}

fn action_failure(
    target: &ImportTarget,
    kind: ImportFailureKind,
    request: &ImportExecuteRequest,
    error: impl std::fmt::Display,
) -> ImportFailure {
    ImportFailure::new(
        ImportFailurePhase::Execution,
        kind,
        target.clone(),
        ImportFailureContext::Action {
            source_path: request.source_path().to_string(),
            action: Box::new(request.identity().clone()),
        },
        error.to_string(),
    )
    .expect("validated worker action failure context must be valid")
}

fn target_label(target: &ImportTarget) -> String {
    serde_json::to_string(target).expect("import target must serialize")
}

#[cfg(test)]
mod tests;
