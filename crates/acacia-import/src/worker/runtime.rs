use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_asset::{
    ImportAnalyzeRequest, ImportExecuteRequest, ImportProgressSink, ImportProgressUpdate,
    ImportTarget, ImportValidateSettingsRequest, Importer, ImporterCatalog, ImporterCatalogEntry,
    ImporterCatalogError, ImporterImplementation, ImporterRequest, ImporterResponse,
};
use acacia_dylib::FunctionRegistry;
use acacia_import_protocol::{
    CoordinatorFrame, FrameError, ImportFailure, ImportFailureContext, ImportFailureKind,
    ImportFailurePhase, ImporterCompletion, ImporterInvocation, ImporterInvocationOutcome,
    ManagedImporterRuntime, NativeImporterArtifact, WorkerFatal, WorkerFrame, WorkerHello,
    WorkerInitialization, WorkerReady, read_coordinator_frame, read_session_token,
    write_worker_frame, write_worker_hello,
};

use super::builtins;
use super::capabilities::validate_engine_package_capabilities;
use crate::managed_importer::{LoadedManagedImporter, load_managed_importers};
use crate::pipeline::failure::with_import_field;
use acacia_import_core::ImporterRegistry;
use acacia_import_core::typed_data::{TypedDataImporter, TypedDataImporters};

mod builtin_catalog;
mod coordinator_input;
mod failure_context;
mod initialization_error;

use coordinator_input::{CoordinatorInput, CoordinatorInputEvent};
use failure_context::{
    action_failure, exact_artifact_path, failure_scope, source_failure, target_label,
};
pub(super) use initialization_error::WorkerRuntimeInitializationError;

pub fn run_stdio() -> Result<(), WorkerProcessError> {
    let executable = std::env::current_exe().map_err(WorkerProcessError::CurrentExecutable)?;
    let worker_build_identity = acacia_asset::hash_file(&executable).map_err(|source| {
        WorkerProcessError::HashExecutable {
            path: executable,
            source,
        }
    })?;
    let stdout = std::io::stdout();
    serve(
        StdinReader,
        &mut stdout.lock(),
        std::process::id(),
        worker_build_identity.to_string(),
    )
}

fn serve(
    mut reader: impl Read + Send + 'static,
    writer: &mut impl Write,
    pid: u32,
    worker_build_identity: String,
) -> Result<(), WorkerProcessError> {
    // The coordinator's first stdin frame is the session token this worker
    // proves itself with in its hello.
    let session_token =
        read_session_token(&mut reader).map_err(WorkerProcessError::SessionToken)?;
    write_worker_hello(writer, &WorkerHello::new(session_token, pid))?;
    let initialization = match read_coordinator_frame(&mut reader) {
        Ok(CoordinatorFrame::Initialize(initialization)) => initialization,
        Ok(_) => return reject(writer, "worker expected exactly one initialization frame"),
        Err(error) => {
            return reject(
                writer,
                format!("worker could not read initialization frame: {error}"),
            );
        }
    };
    let runtime = match WorkerRuntime::initialize(&initialization) {
        Ok(runtime) => runtime,
        Err(error) => {
            return reject(
                writer,
                format!("worker initialization was rejected: {error}"),
            );
        }
    };
    let ready = match WorkerReady::new(runtime.catalog().clone(), worker_build_identity) {
        Ok(ready) => ready,
        Err(error) => {
            return reject(
                writer,
                format!("worker could not construct its ready frame: {error}"),
            );
        }
    };
    if let Err(error) = ready.validate_catalog_provenance(&initialization) {
        return reject(
            writer,
            format!("worker catalog provenance is invalid: {error}"),
        );
    }
    write_worker_frame(writer, &WorkerFrame::Ready(ready))?;

    let input = CoordinatorInput::start(reader).map_err(|error| WorkerProcessError::Fatal {
        message: format!("worker could not start its coordinator input thread: {error}"),
    })?;
    loop {
        let event = match input.recv() {
            Ok(event) => event,
            Err(error) => {
                return reject(
                    writer,
                    format!("worker coordinator input thread stopped: {error}"),
                );
            }
        };
        match event {
            CoordinatorInputEvent::Initialize => {
                return reject(writer, "worker received more than one initialization frame");
            }
            CoordinatorInputEvent::Shutdown => return Ok(()),
            CoordinatorInputEvent::ProtocolViolation(message) => {
                let error = WorkerProcessError::InvocationProtocol { message };
                return reject(writer, error.to_string());
            }
            CoordinatorInputEvent::ReadFailed(error) => {
                return reject(
                    writer,
                    format!("worker could not read coordinator frame: {error}"),
                );
            }
            CoordinatorInputEvent::Invoke {
                invocation,
                cancellation,
            } => {
                let request_id = invocation.request_id();
                let mut progress = WorkerProgressWriter {
                    writer: &mut *writer,
                    request_id,
                    cancellation,
                    error: None,
                };
                let outcome = runtime.invoke(*invocation, &mut progress);
                let completed = input.complete(request_id);
                progress.finish()?;
                if let Err(message) = completed {
                    let error = WorkerProcessError::InvocationProtocol { message };
                    return reject(writer, error.to_string());
                }
                write_worker_frame(
                    writer,
                    &WorkerFrame::Completed(ImporterCompletion {
                        request_id,
                        outcome,
                    }),
                )?;
            }
        }
    }
}

struct WorkerProgressWriter<'a, W: Write> {
    writer: &'a mut W,
    request_id: u64,
    cancellation: Arc<AtomicBool>,
    error: Option<FrameError>,
}

impl<W: Write> WorkerProgressWriter<'_, W> {
    fn finish(self) -> Result<(), FrameError> {
        match self.error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

impl<W: Write> ImportProgressSink for WorkerProgressWriter<'_, W> {
    fn report(&mut self, update: ImportProgressUpdate) {
        if self.error.is_some() {
            return;
        }
        if let Err(error) = write_worker_frame(
            self.writer,
            &WorkerFrame::Progress {
                request_id: self.request_id,
                update,
            },
        ) {
            self.error = Some(error);
        }
    }

    fn is_cancelled(&self) -> bool {
        self.cancellation.load(Ordering::Acquire)
    }
}

struct StdinReader;

impl Read for StdinReader {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        std::io::stdin().lock().read(buffer)
    }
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
    #[error("failed to read the worker session token from stdin: {0}")]
    SessionToken(FrameError),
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
    typed_data: TypedDataImporters,
    catalog: ImporterCatalog,
    _libraries: FunctionRegistry,
}

impl WorkerRuntime {
    pub(super) fn initialize(
        initialization: &WorkerInitialization,
    ) -> Result<Self, WorkerRuntimeInitializationError> {
        let required_packages = builtin_catalog::required_engine_packages(initialization);
        validate_engine_package_capabilities(&required_packages)?;
        let mut runtime = Self {
            target: initialization.target().clone(),
            engine_identity: initialization.engine_identity().to_string(),
            importers: Vec::new(),
            importer_indices: HashMap::new(),
            typed_data: TypedDataImporters::reserved(),
            catalog: ImporterCatalog::empty(),
            _libraries: FunctionRegistry::new(),
        };
        builtins::register_enabled_importers(&mut runtime, |package| {
            required_packages
                .binary_search_by(|candidate| candidate.as_str().cmp(package))
                .is_ok()
        });
        runtime.catalog =
            builtin_catalog::scope_editor_ui_importers(runtime.catalog, initialization);
        runtime.load_native_importers(initialization.native_importers())?;
        if let Some(managed) = initialization.managed_importers() {
            runtime.load_managed_importers(managed)?;
        }
        runtime.catalog = runtime
            .catalog
            .with_script_crates(initialization.script_crates().to_vec())
            .map_err(|source| WorkerRuntimeInitializationError::ScriptCrates(Box::new(source)))?;
        Ok(runtime)
    }

    pub(super) fn catalog(&self) -> &ImporterCatalog {
        &self.catalog
    }

    pub(super) fn invoke(
        &self,
        invocation: ImporterInvocation,
        progress: &mut dyn ImportProgressSink,
    ) -> ImporterInvocationOutcome {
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
        match self.dispatch(importer, request, progress) {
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
            // SAFETY: `artifact` is a native importer the host built for this
            // project and attested by digest. `load_verified` maps only a file
            // with that digest, so the initializers that run are the attested
            // project importer's, which the worker trusts like the project's
            // other plugins.
            let library = unsafe {
                self._libraries
                    .load_verified(&library_path, artifact.sha256())
            }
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

    fn load_managed_importers(
        &mut self,
        managed: &ManagedImporterRuntime,
    ) -> Result<(), WorkerRuntimeInitializationError> {
        let loaded = load_managed_importers(managed)
            .map_err(|error| WorkerRuntimeInitializationError::ManagedImporters(Box::new(error)))?;
        for LoadedManagedImporter {
            assembly_path,
            assembly_sha256,
            importer,
        } in loaded
        {
            let importer_id = importer.metadata().id;
            self.register(
                importer,
                ImporterImplementation::Managed { assembly_sha256 },
            )
            .map_err(|source| {
                WorkerRuntimeInitializationError::RegisterManagedImporter {
                    assembly: assembly_path,
                    importer_id,
                    source: Box::new(source),
                }
            })?;
        }
        Ok(())
    }

    fn validate_request(
        &self,
        entry: &ImporterCatalogEntry,
        request: &ImporterRequest,
    ) -> Result<(), String> {
        let source_key = match request {
            ImporterRequest::ValidateSettings(_) => None,
            ImporterRequest::Analyze(request) => Some(request.source_key()),
            ImporterRequest::Execute(request) => Some(request.source_key()),
        };
        if source_key.is_some_and(|key| {
            !self
                .catalog
                .claims_source(entry, std::path::Path::new(key.as_str()))
        }) {
            return Err(format!(
                "source is outside the extension and folder scope of importer `{}`",
                entry.metadata().id
            ));
        }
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
        progress: &mut dyn ImportProgressSink,
    ) -> Result<ImporterResponse, ImportFailure> {
        match request {
            ImporterRequest::ValidateSettings(request) => self.validate_settings(importer, request),
            ImporterRequest::Analyze(request) => self.analyze(importer, request),
            ImporterRequest::Execute(request) => self.execute(importer, request, progress),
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
                let failure = source_failure(
                    &self.target,
                    ImportFailurePhase::Analysis,
                    ImportFailureKind::ImporterRejected,
                    importer.metadata().id,
                    &request,
                    &error,
                );
                with_import_field(failure, &error)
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
        progress: &mut dyn ImportProgressSink,
    ) -> Result<ImporterResponse, ImportFailure> {
        let result = importer.execute(&request, progress).map_err(|error| {
            let failure = action_failure(
                &self.target,
                ImportFailureKind::ImporterRejected,
                &request,
                &error,
            );
            with_import_field(failure, &error)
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

impl ImporterRegistry for WorkerRuntime {
    fn register_builtin(&mut self, importer: impl Importer) {
        self.register(importer, ImporterImplementation::BuiltIn)
            .expect("built-in importers must form a valid collision-free catalog");
    }

    fn register_typed_data(&mut self, importer: Arc<dyn TypedDataImporter>) {
        self.typed_data.insert(importer);
    }

    fn take_typed_data_importers(&mut self) -> TypedDataImporters {
        std::mem::take(&mut self.typed_data)
    }
}

#[cfg(test)]
#[path = "../tests/worker/runtime/mod.rs"]
mod tests;
