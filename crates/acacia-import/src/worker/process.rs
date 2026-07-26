use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use acacia_asset::{
    ImportTarget, ImporterCatalog, ImporterRequest, ImporterResponse, Sha256Digest,
};
use acacia_import_protocol::{
    read_worker_frame, read_worker_hello, validate_failure_match, validate_operation_match,
    write_coordinator_frame, CoordinatorFrame, ImporterInvocation, ImporterInvocationOutcome,
    SessionToken, WorkerFrame, WorkerInitialization,
};
use uuid::Uuid;

use super::containment::{child_has_exited, wait_error_means_reaped, ProcessContainment};
use super::executable::{validate_worker_executable, WORKER_SESSION_TOKEN_ENV};
use super::process_error::{InvocationError, WorkerStartupError, WorkerTransportError};
use super::process_retirement::ProcessRetirement;

const PROCESS_POLL_INTERVAL: Duration = Duration::from_millis(10);

type SharedProcess = Arc<Mutex<ProcessState>>;

#[derive(Clone)]
pub(super) struct WorkerLaunchIdentity {
    executable: PathBuf,
    sha256: Sha256Digest,
}

impl WorkerLaunchIdentity {
    pub(super) fn executable(&self) -> &Path {
        &self.executable
    }
}

pub(super) struct WorkerProcess {
    process: SharedProcess,
    commands: Option<mpsc::Sender<DriverCommand>>,
    driver: Option<JoinHandle<()>>,
    reaper: Option<mpsc::Sender<ReapCommand>>,
    retirement: Option<ProcessRetirement>,
    cleanup_handed_off: bool,
}

impl WorkerProcess {
    pub(super) fn start(
        executable: &Path,
        initialization: &WorkerInitialization,
        timeout: Duration,
        expected: Option<&WorkerLaunchIdentity>,
        retirement: ProcessRetirement,
    ) -> Result<(Self, ImporterCatalog, WorkerLaunchIdentity), WorkerStartupError> {
        let result = Self::start_inner(
            executable,
            initialization,
            timeout,
            expected,
            retirement.clone(),
        );
        if result.is_err() {
            retirement.complete_if_owned();
        }
        result
    }

    fn start_inner(
        executable: &Path,
        initialization: &WorkerInitialization,
        timeout: Duration,
        expected: Option<&WorkerLaunchIdentity>,
        retirement: ProcessRetirement,
    ) -> Result<(Self, ImporterCatalog, WorkerLaunchIdentity), WorkerStartupError> {
        let deadline = Instant::now()
            .checked_add(timeout)
            .expect("validated worker startup timeout must fit an instant");
        let requested_executable = executable.to_path_buf();
        let executable =
            validate_worker_executable(requested_executable.clone()).map_err(|error| {
                WorkerStartupError::InvalidExecutable {
                    path: requested_executable,
                    message: error.to_string(),
                }
            })?;
        let sha256 = acacia_asset::hash_file(&executable).map_err(|source| {
            WorkerStartupError::HashExecutable {
                path: executable.clone(),
                source,
            }
        })?;
        if let Some(expected) = expected {
            if sha256 != expected.sha256 {
                return Err(WorkerStartupError::ExecutableChanged {
                    path: executable,
                    expected: expected.sha256.clone(),
                    actual: sha256,
                });
            }
        }
        let identity = WorkerLaunchIdentity {
            executable: executable.clone(),
            sha256,
        };
        let token = random_session_token();
        let (process, stdin, stdout, process_id) = spawn_contained(&executable, &token)?;
        let reaper = start_reaper(Arc::clone(&process)).map_err(|source| {
            terminate_shared_process(&process);
            reap_shared_process(&process);
            WorkerStartupError::ReaperThread {
                path: executable.clone(),
                source,
            }
        })?;
        let (commands_tx, commands_rx) = mpsc::channel();
        let (startup_tx, startup_rx) = mpsc::sync_channel(1);
        let driver_path = executable.clone();
        let driver_initialization = initialization.clone();
        let expected_build_identity = identity.sha256.to_string();
        let driver = match std::thread::Builder::new()
            .name("acacia-import-protocol".to_string())
            .spawn(move || {
                run_driver(
                    stdin,
                    stdout,
                    commands_rx,
                    startup_tx,
                    driver_path,
                    process_id,
                    token,
                    driver_initialization,
                    expected_build_identity,
                )
            }) {
            Ok(driver) => driver,
            Err(source) => {
                terminate_shared_process(&process);
                handoff_reaper(&process, reaper, None, retirement);
                return Err(WorkerStartupError::DriverThread {
                    path: executable,
                    source,
                });
            }
        };
        let startup_result = startup_rx.recv_timeout(remaining_until(deadline));
        if Instant::now() >= deadline {
            terminate_shared_process(&process);
            handoff_reaper(&process, reaper, Some(driver), retirement);
            return Err(WorkerStartupError::TimedOut {
                path: executable,
                timeout,
            });
        }
        let catalog = match startup_result {
            Ok(Ok(catalog)) => catalog,
            Ok(Err(error)) => {
                terminate_shared_process(&process);
                handoff_reaper(&process, reaper, Some(driver), retirement);
                return Err(error);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                terminate_shared_process(&process);
                handoff_reaper(&process, reaper, Some(driver), retirement);
                return Err(WorkerStartupError::TimedOut {
                    path: executable,
                    timeout,
                });
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                terminate_shared_process(&process);
                handoff_reaper(&process, reaper, Some(driver), retirement);
                return Err(WorkerStartupError::DriverStopped { path: executable });
            }
        };
        Ok((
            Self {
                process,
                commands: Some(commands_tx),
                driver: Some(driver),
                reaper: Some(reaper),
                retirement: Some(retirement),
                cleanup_handed_off: false,
            },
            catalog,
            identity,
        ))
    }

    pub(super) fn is_running(&self) -> bool {
        matches!(has_exited_shared(&self.process), Ok(false))
    }

    pub(super) fn invoke(
        &mut self,
        importer_id: &str,
        request: &ImporterRequest,
        target: &ImportTarget,
        timeout: Duration,
    ) -> Result<ImporterResponse, InvocationError> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.commands()
            .send(DriverCommand::Invoke {
                importer_id: importer_id.to_string(),
                request: request.clone(),
                target: target.clone(),
                reply: reply_tx,
            })
            .map_err(|_| InvocationError::Transport(WorkerTransportError::DriverStopped))?;
        match reply_rx.recv_timeout(timeout) {
            Ok(result) => result,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                Err(InvocationError::Transport(WorkerTransportError::TimedOut {
                    timeout,
                }))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(InvocationError::Transport(
                WorkerTransportError::DriverStopped,
            )),
        }
    }

    pub(super) fn shutdown_until(mut self, deadline: Instant) {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        let sent = self
            .commands()
            .send(DriverCommand::Shutdown { reply: reply_tx })
            .is_ok();
        let acknowledged = sent && reply_rx.recv_timeout(remaining_until(deadline)).is_ok();
        if acknowledged {
            let _ = wait_for_exit_until(&self.process, deadline);
        }
        terminate_shared_process(&self.process);
        self.handoff_cleanup();
    }

    pub(super) fn terminate(mut self) {
        terminate_shared_process(&self.process);
        self.handoff_cleanup();
    }

    fn commands(&self) -> &mpsc::Sender<DriverCommand> {
        self.commands
            .as_ref()
            .expect("active worker process must own its protocol command channel")
    }

    fn handoff_cleanup(&mut self) {
        if self.cleanup_handed_off {
            return;
        }
        drop(self.commands.take());
        handoff_reaper(
            &self.process,
            self.reaper
                .take()
                .expect("active worker process must own its process reaper"),
            self.driver.take(),
            self.retirement
                .take()
                .expect("active worker process must own its retirement notification"),
        );
        self.cleanup_handed_off = true;
    }
}

impl Drop for WorkerProcess {
    fn drop(&mut self) {
        if !self.cleanup_handed_off {
            terminate_shared_process(&self.process);
            self.handoff_cleanup();
        }
    }
}

enum DriverCommand {
    Invoke {
        importer_id: String,
        request: ImporterRequest,
        target: ImportTarget,
        reply: mpsc::SyncSender<Result<ImporterResponse, InvocationError>>,
    },
    Shutdown {
        reply: mpsc::SyncSender<()>,
    },
}

struct ReapCommand {
    driver: Option<JoinHandle<()>>,
    retirement: ProcessRetirement,
}

fn run_driver(
    mut stdin: ChildStdin,
    mut stdout: ChildStdout,
    commands: mpsc::Receiver<DriverCommand>,
    startup: mpsc::SyncSender<Result<ImporterCatalog, WorkerStartupError>>,
    executable: PathBuf,
    process_id: u32,
    token: SessionToken,
    initialization: WorkerInitialization,
    expected_build_identity: String,
) {
    let catalog = startup_handshake(
        &mut stdin,
        &mut stdout,
        &executable,
        process_id,
        &token,
        &initialization,
        expected_build_identity,
    );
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
                    &mut stdin,
                    &mut stdout,
                    &mut next_request_id,
                    &importer_id,
                    &request,
                    &target,
                );
                if reply.send(result).is_err() {
                    return;
                }
            }
            DriverCommand::Shutdown { reply } => {
                let _ = write_coordinator_frame(&mut stdin, &CoordinatorFrame::Shutdown);
                drop(stdin);
                let _ = reply.send(());
                return;
            }
        }
    }
}

fn invoke_protocol(
    stdin: &mut ChildStdin,
    stdout: &mut ChildStdout,
    next_request_id: &mut u64,
    importer_id: &str,
    request: &ImporterRequest,
    target: &ImportTarget,
) -> Result<ImporterResponse, InvocationError> {
    let request_id = *next_request_id;
    *next_request_id = (*next_request_id).checked_add(1).ok_or_else(|| {
        InvocationError::Transport(WorkerTransportError::Protocol(
            "import worker request id exhausted".into(),
        ))
    })?;
    let invocation =
        ImporterInvocation::new(request_id, importer_id, request.clone()).map_err(|error| {
            InvocationError::Transport(WorkerTransportError::Protocol(error.to_string()))
        })?;
    write_coordinator_frame(stdin, &CoordinatorFrame::Invoke(invocation)).map_err(|error| {
        InvocationError::Transport(WorkerTransportError::Protocol(format!(
            "failed to send import worker request: {error}"
        )))
    })?;
    let frame = read_worker_frame(stdout).map_err(|error| {
        InvocationError::Transport(WorkerTransportError::Protocol(format!(
            "failed to read import worker response: {error}"
        )))
    })?;
    let completion = match frame {
        WorkerFrame::Completed(completion) => completion,
        WorkerFrame::Fatal(fatal) => {
            return Err(InvocationError::Transport(WorkerTransportError::Protocol(
                format!("import worker terminated the session: {}", fatal.message),
            )));
        }
        WorkerFrame::Ready(_) => {
            return Err(InvocationError::Transport(WorkerTransportError::Protocol(
                "import worker sent a second readiness frame".to_string(),
            )));
        }
    };
    if completion.request_id != request_id {
        return Err(InvocationError::Transport(WorkerTransportError::Protocol(
            format!(
                "import worker completed request {} while request {request_id} was active",
                completion.request_id
            ),
        )));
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

fn startup_handshake(
    stdin: &mut ChildStdin,
    stdout: &mut ChildStdout,
    executable: &Path,
    process_id: u32,
    token: &SessionToken,
    initialization: &WorkerInitialization,
    expected_build_identity: String,
) -> Result<ImporterCatalog, WorkerStartupError> {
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
    write_coordinator_frame(stdin, &CoordinatorFrame::Initialize(initialization.clone())).map_err(
        |source| WorkerStartupError::WriteInitialization {
            path: executable.to_path_buf(),
            source,
        },
    )?;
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

fn spawn_contained(
    executable: &Path,
    token: &SessionToken,
) -> Result<(SharedProcess, ChildStdin, ChildStdout, u32), WorkerStartupError> {
    let mut command = Command::new(executable);
    command
        .env(WORKER_SESSION_TOKEN_ENV, token.to_hex())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    ProcessContainment::prepare(&mut command);
    let mut child = command
        .spawn()
        .map_err(|source| WorkerStartupError::Spawn {
            path: executable.to_path_buf(),
            source,
        })?;
    let containment = ProcessContainment::attach(&child).map_err(|source| {
        let _ = child.kill();
        let _ = child.wait();
        WorkerStartupError::Containment {
            path: executable.to_path_buf(),
            source,
        }
    })?;
    let process_id = child.id();
    let stdin = match child.stdin.take() {
        Some(stdin) => stdin,
        None => {
            terminate_child(&mut child, &containment);
            return Err(WorkerStartupError::MissingStdin {
                path: executable.to_path_buf(),
            });
        }
    };
    let stdout = match child.stdout.take() {
        Some(stdout) => stdout,
        None => {
            terminate_child(&mut child, &containment);
            return Err(WorkerStartupError::MissingStdout {
                path: executable.to_path_buf(),
            });
        }
    };
    let process = Arc::new(Mutex::new(ProcessState {
        child,
        containment,
        termination_requested: false,
    }));
    Ok((process, stdin, stdout, process_id))
}

struct ProcessState {
    child: Child,
    containment: ProcessContainment,
    termination_requested: bool,
}

fn terminate_shared_process(process: &SharedProcess) {
    let mut process = process
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if process.termination_requested {
        return;
    }
    process.termination_requested = true;
    process.containment.terminate(process.child.id());
    if !child_has_exited(&mut process.child).unwrap_or(false) {
        let _ = process.child.kill();
    }
}

fn terminate_child(child: &mut Child, containment: &ProcessContainment) {
    containment.terminate(child.id());
    let _ = child.kill();
    let _ = child.wait();
}

fn has_exited_shared(process: &SharedProcess) -> std::io::Result<bool> {
    let mut process = process
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    child_has_exited(&mut process.child)
}

fn wait_for_exit_until(process: &SharedProcess, deadline: Instant) -> bool {
    loop {
        if matches!(has_exited_shared(process), Ok(true)) {
            return true;
        }
        let remaining = remaining_until(deadline);
        if remaining.is_zero() {
            return false;
        }
        std::thread::sleep(remaining.min(PROCESS_POLL_INTERVAL));
    }
}

fn start_reaper(process: SharedProcess) -> std::io::Result<mpsc::Sender<ReapCommand>> {
    let (sender, receiver) = mpsc::channel::<ReapCommand>();
    std::thread::Builder::new()
        .name("acacia-import-reaper".to_string())
        .spawn(move || {
            let Ok(command) = receiver.recv() else {
                return;
            };
            reap_shared_process(&process);
            drop(process);
            if let Some(driver) = command.driver {
                let _ = driver.join();
            }
            command.retirement.complete();
        })?;
    Ok(sender)
}

fn handoff_reaper(
    process: &SharedProcess,
    reaper: mpsc::Sender<ReapCommand>,
    driver: Option<JoinHandle<()>>,
    retirement: ProcessRetirement,
) {
    retirement.defer();
    if let Err(error) = reaper.send(ReapCommand { driver, retirement }) {
        let command = error.0;
        terminate_shared_process(process);
        reap_shared_process(process);
        if let Some(driver) = command.driver {
            let _ = driver.join();
        }
        command.retirement.complete();
    }
}

fn reap_shared_process(process: &SharedProcess) {
    loop {
        let result = process
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .child
            .wait();
        match result {
            Ok(_) => return,
            Err(error) if wait_error_means_reaped(&error) => return,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => std::thread::sleep(PROCESS_POLL_INTERVAL),
        }
    }
}

fn remaining_until(deadline: Instant) -> Duration {
    deadline.saturating_duration_since(Instant::now())
}

fn random_session_token() -> SessionToken {
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    let mut bytes = [0_u8; 32];
    bytes[..16].copy_from_slice(first.as_bytes());
    bytes[16..].copy_from_slice(second.as_bytes());
    SessionToken::new(bytes)
}

#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "process/tests.rs"]
mod tests;
