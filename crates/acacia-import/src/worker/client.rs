use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;

use acacia_asset::{ImportTarget, ImporterCatalog, ImporterRequest, ImporterResponse};
use acacia_import_protocol::{
    read_worker_frame, read_worker_hello, validate_failure_match, validate_operation_match,
    write_coordinator_frame, CoordinatorFrame, FrameError, HelloError, ImportFailure,
    ImporterInvocation, ImporterInvocationOutcome, SessionToken, WorkerCatalogProvenanceError,
    WorkerFrame, WorkerInitialization,
};
use uuid::Uuid;

use super::executable::{validate_worker_executable, WORKER_SESSION_TOKEN_ENV};
use super::failure;

#[derive(Debug, thiserror::Error)]
pub enum WorkerStartupError {
    #[error("invalid import worker executable `{path}`: {message}")]
    InvalidExecutable { path: PathBuf, message: String },
    #[error("failed to hash import worker `{path}` before launch: {source}")]
    HashExecutable {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to start import worker `{path}`: {source}")]
    Spawn {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("import worker `{path}` did not provide a protocol stdin pipe")]
    MissingStdin { path: PathBuf },
    #[error("import worker `{path}` did not provide a protocol stdout pipe")]
    MissingStdout { path: PathBuf },
    #[error("failed to read import worker `{path}` hello: {source}")]
    ReadHello { path: PathBuf, source: FrameError },
    #[error("import worker `{path}` failed hello authentication: {source}")]
    AuthenticateHello { path: PathBuf, source: HelloError },
    #[error("failed to initialize import worker `{path}`: {source}")]
    WriteInitialization { path: PathBuf, source: FrameError },
    #[error("failed to read import worker `{path}` readiness: {source}")]
    ReadReady { path: PathBuf, source: FrameError },
    #[error("import worker `{path}` rejected initialization: {message}")]
    Fatal { path: PathBuf, message: String },
    #[error("import worker `{path}` sent `{frame}` instead of readiness")]
    UnexpectedReadyFrame { path: PathBuf, frame: &'static str },
    #[error("import worker `{path}` build identity `{actual}` does not match `{expected}`")]
    BuildIdentity {
        path: PathBuf,
        expected: String,
        actual: String,
    },
    #[error("import worker `{path}` returned an invalid catalog: {source}")]
    CatalogProvenance {
        path: PathBuf,
        source: WorkerCatalogProvenanceError,
    },
}

pub(crate) struct WorkerClient {
    target: ImportTarget,
    process: Mutex<Option<WorkerProcess>>,
}

impl WorkerClient {
    pub(crate) fn start(
        executable: &Path,
        initialization: &WorkerInitialization,
    ) -> Result<(Self, ImporterCatalog), WorkerStartupError> {
        let requested_executable = executable.to_path_buf();
        let executable =
            validate_worker_executable(requested_executable.clone()).map_err(|error| {
                WorkerStartupError::InvalidExecutable {
                    path: requested_executable,
                    message: error.to_string(),
                }
            })?;
        let expected_build_identity = acacia_asset::hash_file(&executable).map_err(|source| {
            WorkerStartupError::HashExecutable {
                path: executable.clone(),
                source,
            }
        })?;
        let expected_build_identity = expected_build_identity.to_string();
        let token = random_session_token();
        let mut guard = StartupGuard::spawn(&executable, &token)?;
        let pid = guard
            .child
            .as_ref()
            .expect("startup guard must own its child")
            .id();
        let hello = read_worker_hello(guard.stdout_mut()).map_err(|source| {
            WorkerStartupError::ReadHello {
                path: executable.clone(),
                source,
            }
        })?;
        hello
            .validate(&token, pid)
            .map_err(|source| WorkerStartupError::AuthenticateHello {
                path: executable.clone(),
                source,
            })?;
        write_coordinator_frame(
            guard.stdin_mut(),
            &CoordinatorFrame::Initialize(initialization.clone()),
        )
        .map_err(|source| WorkerStartupError::WriteInitialization {
            path: executable.clone(),
            source,
        })?;
        let ready = match read_worker_frame(guard.stdout_mut()).map_err(|source| {
            WorkerStartupError::ReadReady {
                path: executable.clone(),
                source,
            }
        })? {
            WorkerFrame::Ready(ready) => ready,
            WorkerFrame::Fatal(fatal) => {
                return Err(WorkerStartupError::Fatal {
                    path: executable.clone(),
                    message: fatal.message,
                });
            }
            WorkerFrame::Completed(_) => {
                return Err(WorkerStartupError::UnexpectedReadyFrame {
                    path: executable.clone(),
                    frame: "completed",
                });
            }
        };
        if ready.worker_build_identity() != expected_build_identity {
            return Err(WorkerStartupError::BuildIdentity {
                path: executable.clone(),
                expected: expected_build_identity,
                actual: ready.worker_build_identity().to_string(),
            });
        }
        ready
            .validate_catalog_provenance(initialization)
            .map_err(|source| WorkerStartupError::CatalogProvenance {
                path: executable,
                source,
            })?;
        let catalog = ready.catalog().clone();
        let process = guard.finish();
        Ok((
            Self {
                target: initialization.target().clone(),
                process: Mutex::new(Some(process)),
            },
            catalog,
        ))
    }

    pub(crate) fn invoke(
        &self,
        importer_id: &str,
        request: ImporterRequest,
    ) -> Result<ImporterResponse, ImportFailure> {
        if let Some(message) = invocation_contract_error(importer_id, &request, &self.target) {
            return Err(failure::invalid_invocation(
                &self.target,
                importer_id,
                &request,
                message,
            ));
        }
        let mut process = self.process.lock().map_err(|error| {
            failure::unavailable(
                &self.target,
                importer_id,
                &request,
                format!("import worker state lock is poisoned: {error}"),
            )
        })?;
        let Some(active) = process.as_mut() else {
            return Err(failure::unavailable(
                &self.target,
                importer_id,
                &request,
                "import worker is no longer available",
            ));
        };
        match active.invoke(importer_id, &request, &self.target) {
            Ok(response) => Ok(response),
            Err(InvocationError::Remote(remote)) => Err(remote),
            Err(InvocationError::Transport(message)) => {
                let failed = process
                    .take()
                    .expect("active import worker must remain present until transport failure");
                failed.terminate();
                Err(failure::unavailable(
                    &self.target,
                    importer_id,
                    &request,
                    message,
                ))
            }
        }
    }
}

impl Drop for WorkerClient {
    fn drop(&mut self) {
        let process = match self.process.get_mut() {
            Ok(process) => process,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(process) = process.take() {
            process.shutdown();
        }
    }
}

struct WorkerProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: ChildStdout,
    next_request_id: u64,
}

impl WorkerProcess {
    fn invoke(
        &mut self,
        importer_id: &str,
        request: &ImporterRequest,
        target: &ImportTarget,
    ) -> Result<ImporterResponse, InvocationError> {
        let request_id = self.next_request_id;
        self.next_request_id = self.next_request_id.checked_add(1).ok_or_else(|| {
            InvocationError::Transport("import worker request id exhausted".into())
        })?;
        let invocation = ImporterInvocation::new(request_id, importer_id, request.clone())
            .map_err(|error| InvocationError::Transport(error.to_string()))?;
        write_coordinator_frame(&mut self.stdin, &CoordinatorFrame::Invoke(invocation)).map_err(
            |error| {
                InvocationError::Transport(format!("failed to send import worker request: {error}"))
            },
        )?;
        let frame = read_worker_frame(&mut self.stdout).map_err(|error| {
            InvocationError::Transport(format!("failed to read import worker response: {error}"))
        })?;
        let completion = match frame {
            WorkerFrame::Completed(completion) => completion,
            WorkerFrame::Fatal(fatal) => {
                return Err(InvocationError::Transport(format!(
                    "import worker terminated the session: {}",
                    fatal.message
                )));
            }
            WorkerFrame::Ready(_) => {
                return Err(InvocationError::Transport(
                    "import worker sent a second readiness frame".to_string(),
                ));
            }
        };
        if completion.request_id != request_id {
            return Err(InvocationError::Transport(format!(
                "import worker completed request {} while request {request_id} was active",
                completion.request_id
            )));
        }
        match completion.outcome {
            ImporterInvocationOutcome::Completed(response) => {
                validate_operation_match(request, &response).map_err(|error| {
                    InvocationError::Transport(format!(
                        "import worker returned the wrong operation: {error}"
                    ))
                })?;
                Ok(response)
            }
            ImporterInvocationOutcome::Failed(remote) => {
                validate_failure_match(importer_id, request, target, &remote).map_err(|error| {
                    InvocationError::Transport(format!(
                        "import worker returned a failure for another request: {error}"
                    ))
                })?;
                Err(InvocationError::Remote(remote))
            }
        }
    }

    fn shutdown(mut self) {
        if write_coordinator_frame(&mut self.stdin, &CoordinatorFrame::Shutdown).is_err() {
            self.terminate();
            return;
        }
        drop(self.stdin);
        match self.child.wait() {
            Ok(status) if status.success() => {}
            Ok(_) | Err(_) => {
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }
    }

    fn terminate(mut self) {
        drop(self.stdin);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

enum InvocationError {
    Remote(ImportFailure),
    Transport(String),
}

struct StartupGuard {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout: Option<ChildStdout>,
}

impl StartupGuard {
    fn spawn(executable: &Path, token: &SessionToken) -> Result<Self, WorkerStartupError> {
        let mut child = Command::new(executable)
            .env(WORKER_SESSION_TOKEN_ENV, token.to_hex())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|source| WorkerStartupError::Spawn {
                path: executable.to_path_buf(),
                source,
            })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| WorkerStartupError::MissingStdin {
                path: executable.to_path_buf(),
            })?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| WorkerStartupError::MissingStdout {
                path: executable.to_path_buf(),
            })?;
        Ok(Self {
            child: Some(child),
            stdin: Some(stdin),
            stdout: Some(stdout),
        })
    }

    fn stdin_mut(&mut self) -> &mut ChildStdin {
        self.stdin
            .as_mut()
            .expect("startup guard must own protocol stdin")
    }

    fn stdout_mut(&mut self) -> &mut ChildStdout {
        self.stdout
            .as_mut()
            .expect("startup guard must own protocol stdout")
    }

    fn finish(mut self) -> WorkerProcess {
        WorkerProcess {
            child: self.child.take().expect("startup guard must own child"),
            stdin: self.stdin.take().expect("startup guard must own stdin"),
            stdout: self.stdout.take().expect("startup guard must own stdout"),
            next_request_id: 1,
        }
    }
}

impl Drop for StartupGuard {
    fn drop(&mut self) {
        drop(self.stdin.take());
        drop(self.stdout.take());
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn random_session_token() -> SessionToken {
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    let mut bytes = [0_u8; 32];
    bytes[..16].copy_from_slice(first.as_bytes());
    bytes[16..].copy_from_slice(second.as_bytes());
    SessionToken::new(bytes)
}

fn invocation_contract_error(
    importer_id: &str,
    request: &ImporterRequest,
    worker_target: &ImportTarget,
) -> Option<String> {
    match request {
        ImporterRequest::ValidateSettings(_) => None,
        ImporterRequest::Analyze(request) if request.target() != worker_target => {
            Some("analysis target does not match the active worker target".to_string())
        }
        ImporterRequest::Execute(request) if request.target() != worker_target => {
            Some("execution target does not match the active worker target".to_string())
        }
        ImporterRequest::Execute(request) if request.importer().importer_id() != importer_id => {
            Some(format!(
                "execution importer `{}` does not match invoked importer `{importer_id}`",
                request.importer().importer_id()
            ))
        }
        ImporterRequest::Analyze(_) | ImporterRequest::Execute(_) => None,
    }
}
