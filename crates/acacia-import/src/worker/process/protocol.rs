use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
};

use acacia_asset::{ImportProgressUpdate, ImportTarget, ImporterCatalog, ImporterRequest, ImporterResponse};
use acacia_import_protocol::{
    CoordinatorFrame, CoordinatorFrameWriter, ImporterInvocation, ImporterInvocationOutcome, SessionToken, WorkerFrame,
    WorkerInitialization, read_worker_frame, read_worker_hello, validate_failure_match, validate_operation_match,
    write_session_token,
};

use super::super::process_error::{InvocationError, WorkerStartupError, WorkerTransportError};

pub(super) enum DriverCommand {
    Invoke {
        importer_id: String,
        request: Box<ImporterRequest>,
        target: ImportTarget,
        reply: mpsc::SyncSender<InvocationEvent>,
    },
    Shutdown {
        reply: mpsc::SyncSender<()>,
    },
}

pub(super) enum InvocationEvent {
    Started(u64),
    Progress(ImportProgressUpdate),
    Finished(Result<ImporterResponse, InvocationError>),
}

#[expect(
    clippy::too_many_arguments,
    reason = "driver ownership is explicit at its spawn boundary"
)]
pub(super) fn run_driver(
    stdin: Arc<Mutex<CoordinatorFrameWriter<impl Write>>>,
    mut stdout: impl Read,
    commands: mpsc::Receiver<DriverCommand>,
    startup: mpsc::SyncSender<Result<ImporterCatalog, WorkerStartupError>>,
    executable: PathBuf,
    process_id: u32,
    token: SessionToken,
    initialization: WorkerInitialization,
    expected_build_identity: String,
) {
    let catalog = startup_handshake(
        &stdin,
        &mut stdout,
        &executable,
        process_id,
        &token,
        &initialization,
        expected_build_identity,
    );
    if catalog.is_err() {
        // Disconnect the command channel before reporting startup failure so
        // callers synchronized on `startup` observe the closed driver without racing.
        drop(commands);
        let _ = startup.send(catalog);
        return;
    }
    if startup.send(catalog).is_err() {
        return;
    }
    let mut next_request_id = 1;
    while let Ok(command) = commands.recv() {
        match command {
            DriverCommand::Invoke {
                importer_id,
                request,
                target,
                reply,
            } => {
                let result = invoke_protocol(
                    &stdin,
                    &mut stdout,
                    &mut next_request_id,
                    &importer_id,
                    request.as_ref(),
                    &target,
                    &reply,
                );
                if reply.send(InvocationEvent::Finished(result)).is_err() {
                    return;
                }
            }
            DriverCommand::Shutdown { reply } => {
                let _ = write_shared_frame(&stdin, &CoordinatorFrame::Shutdown);
                let _ = reply.send(());
                return;
            }
        }
    }
}

pub(super) fn invoke_protocol(
    stdin: &Mutex<CoordinatorFrameWriter<impl Write>>,
    stdout: &mut impl Read,
    next_request_id: &mut u64,
    importer_id: &str,
    request: &ImporterRequest,
    target: &ImportTarget,
    events: &mpsc::SyncSender<InvocationEvent>,
) -> Result<ImporterResponse, InvocationError> {
    let request_id = *next_request_id;
    *next_request_id = (*next_request_id).checked_add(1).ok_or_else(|| {
        InvocationError::Transport(WorkerTransportError::Protocol(
            "import worker request id exhausted".into(),
        ))
    })?;
    let invocation = ImporterInvocation::new(request_id, importer_id, request.clone())
        .map_err(|error| InvocationError::Transport(WorkerTransportError::Protocol(error.to_string())))?;
    let invoke_frame = CoordinatorFrame::Invoke(Box::new(invocation));
    write_shared_frame(stdin, &invoke_frame).map_err(|error| {
        InvocationError::Transport(WorkerTransportError::Protocol(format!(
            "failed to send import worker request: {error}"
        )))
    })?;
    events
        .send(InvocationEvent::Started(request_id))
        .map_err(|_| InvocationError::Transport(WorkerTransportError::DriverStopped))?;
    let completion = loop {
        let frame = read_worker_frame(stdout).map_err(|error| {
            InvocationError::Transport(WorkerTransportError::Protocol(format!(
                "failed to read import worker response: {error}"
            )))
        })?;
        match frame {
            WorkerFrame::Progress {
                request_id: progress_request_id,
                update,
            } => {
                if progress_request_id != request_id {
                    return Err(InvocationError::Transport(WorkerTransportError::Protocol(format!(
                        "import worker reported progress for request {progress_request_id} while request {request_id} was active"
                    ))));
                }
                events
                    .send(InvocationEvent::Progress(update))
                    .map_err(|_| InvocationError::Transport(WorkerTransportError::DriverStopped))?;
            }
            WorkerFrame::Completed(completion) => break completion,
            WorkerFrame::Fatal(fatal) => {
                return Err(InvocationError::Transport(WorkerTransportError::Protocol(format!(
                    "import worker terminated the session: {}",
                    fatal.message
                ))));
            }
            WorkerFrame::Ready(_) => {
                return Err(InvocationError::Transport(WorkerTransportError::Protocol(
                    "import worker sent a second readiness frame".to_string(),
                )));
            }
        }
    };
    if completion.request_id != request_id {
        return Err(InvocationError::Transport(WorkerTransportError::Protocol(format!(
            "import worker completed request {} while request {request_id} was active",
            completion.request_id
        ))));
    }
    match completion.outcome {
        ImporterInvocationOutcome::Completed(response) => {
            validate_operation_match(request, &response).map_err(|error| {
                InvocationError::Transport(WorkerTransportError::Protocol(format!(
                    "import worker returned the wrong operation: {error}"
                )))
            })?;
            Ok(response)
        }
        ImporterInvocationOutcome::Failed(remote) => {
            validate_failure_match(importer_id, request, target, &remote).map_err(|error| {
                InvocationError::Transport(WorkerTransportError::Protocol(format!(
                    "import worker returned a failure for another request: {error}"
                )))
            })?;
            Err(InvocationError::Remote(remote))
        }
    }
}

pub(super) fn cancel_protocol(
    stdin: &Mutex<CoordinatorFrameWriter<impl Write>>,
    request_id: u64,
) -> Result<(), InvocationError> {
    write_shared_frame(stdin, &CoordinatorFrame::Cancel { request_id }).map_err(|error| {
        InvocationError::Transport(WorkerTransportError::Protocol(format!(
            "failed to cancel import worker request {request_id}: {error}"
        )))
    })
}

fn startup_handshake(
    stdin: &Mutex<CoordinatorFrameWriter<impl Write>>,
    stdout: &mut impl Read,
    executable: &Path,
    process_id: u32,
    token: &SessionToken,
    initialization: &WorkerInitialization,
    expected_build_identity: String,
) -> Result<ImporterCatalog, WorkerStartupError> {
    write_shared_session_token(stdin, token).map_err(|source| WorkerStartupError::WriteSessionToken {
        path: executable.to_path_buf(),
        source,
    })?;
    let hello = read_worker_hello(stdout).map_err(|source| WorkerStartupError::ReadHello {
        path: executable.to_path_buf(),
        source,
    })?;
    hello
        .validate(token, process_id)
        .map_err(|source| WorkerStartupError::AuthenticateHello {
            path: executable.to_path_buf(),
            source,
        })?;
    write_shared_frame(stdin, &CoordinatorFrame::Initialize(Box::new(initialization.clone()))).map_err(|source| {
        WorkerStartupError::WriteInitialization {
            path: executable.to_path_buf(),
            source,
        }
    })?;
    let ready = match read_worker_frame(stdout).map_err(|source| WorkerStartupError::ReadReady {
        path: executable.to_path_buf(),
        source,
    })? {
        WorkerFrame::Ready(ready) => ready,
        WorkerFrame::Fatal(fatal) => {
            return Err(WorkerStartupError::Fatal {
                path: executable.to_path_buf(),
                message: fatal.message,
            });
        }
        WorkerFrame::Completed(_) => {
            return Err(WorkerStartupError::UnexpectedReadyFrame {
                path: executable.to_path_buf(),
                frame: "completed",
            });
        }
        WorkerFrame::Progress { .. } => {
            return Err(WorkerStartupError::UnexpectedReadyFrame {
                path: executable.to_path_buf(),
                frame: "progress",
            });
        }
    };
    if ready.worker_build_identity() != expected_build_identity {
        return Err(WorkerStartupError::BuildIdentity {
            path: executable.to_path_buf(),
            expected: expected_build_identity,
            actual: ready.worker_build_identity().to_string(),
        });
    }
    ready
        .validate_catalog_provenance(initialization)
        .map_err(|source| WorkerStartupError::CatalogProvenance {
            path: executable.to_path_buf(),
            source,
        })?;
    Ok(ready.catalog().clone())
}

fn write_shared_session_token(
    stdin: &Mutex<CoordinatorFrameWriter<impl Write>>,
    token: &SessionToken,
) -> Result<(), acacia_import_protocol::FrameError> {
    let mut stdin = stdin
        .lock()
        .map_err(|_| std::io::Error::other("import worker stdin lock was poisoned before the session token"))?;
    write_session_token(stdin.get_mut(), token)
}

fn write_shared_frame(
    stdin: &Mutex<CoordinatorFrameWriter<impl Write>>,
    frame: &CoordinatorFrame,
) -> Result<(), acacia_import_protocol::FrameError> {
    let mut stdin = stdin
        .lock()
        .map_err(|_| std::io::Error::other("import worker stdin lock was poisoned before a frame write"))?;
    stdin.write_frame(frame)
}
