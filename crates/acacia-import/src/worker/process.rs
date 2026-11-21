use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::ImportPreparationControl;
use acacia_asset::{
    ImportProgressSink, ImportTarget, ImporterCatalog, ImporterRequest, ImporterResponse,
    Sha256Digest,
};
use acacia_import_protocol::{SessionToken, WorkerInitialization};
use uuid::Uuid;

use super::containment::{
    ProcessContainment, ProcessSpawnStage, child_has_exited, wait_error_means_reaped,
};
use super::executable::validate_worker_executable;
use super::process_error::{InvocationError, WorkerStartupError, WorkerTransportError};
use super::process_retirement::ProcessRetirement;

const PROCESS_POLL_INTERVAL: Duration = Duration::from_millis(10);
const CANCELLATION_POLL_INTERVAL: Duration = Duration::from_millis(10);
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_CANCEL_GRACE: Duration = Duration::from_millis(250);

#[path = "process/protocol.rs"]
mod protocol;

#[cfg(all(test, feature = "import-worker-fixtures"))]
use protocol::invoke_protocol;
use protocol::{DriverCommand, InvocationEvent, cancel_protocol, run_driver};

type SharedProcess = Arc<Mutex<ProcessState>>;
type SharedStdin = Arc<Mutex<ChildStdin>>;
type SpawnedWorker = (SharedProcess, ChildStdin, ChildStdout, u32);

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
    control: ImportPreparationControl,
    process: SharedProcess,
    stdin: SharedStdin,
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
        control: &ImportPreparationControl,
    ) -> Result<(Self, ImporterCatalog, WorkerLaunchIdentity), WorkerStartupError> {
        let result = Self::start_inner(
            executable,
            initialization,
            timeout,
            expected,
            retirement.clone(),
            control,
            spawn_contained,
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
        control: &ImportPreparationControl,
        spawn: impl FnOnce(&Path) -> Result<SpawnedWorker, WorkerStartupError>,
    ) -> Result<(Self, ImporterCatalog, WorkerLaunchIdentity), WorkerStartupError> {
        control.check()?;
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
        if let Some(expected) = expected
            && sha256 != expected.sha256
        {
            return Err(WorkerStartupError::ExecutableChanged {
                path: executable,
                expected: expected.sha256.clone(),
                actual: sha256,
            });
        }
        let identity = WorkerLaunchIdentity {
            executable: executable.clone(),
            sha256,
        };
        let token = random_session_token();
        let (process, stdin, stdout, process_id) = spawn(&executable)?;
        // A newly linked Windows executable can take time to launch before
        // its suspended root resumes. Give the running worker its readiness
        // budget; the caller's absolute deadline still covers preparation.
        let deadline = control.deadline_for(timeout);
        let stdin = Arc::new(Mutex::new(stdin));
        let reaper = start_reaper(Arc::clone(&process)).map_err(|source| {
            terminate_shared_process(&process);
            let _ = reap_shared_process_until(&process, Instant::now() + CLEANUP_TIMEOUT);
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
        let driver_stdin = Arc::clone(&stdin);
        let driver = match std::thread::Builder::new()
            .name("acacia-import-protocol".to_string())
            .spawn(move || {
                run_driver(
                    driver_stdin,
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
        let startup_result = loop {
            if let Err(error) = control.check() {
                // Cleanup joins the driver. Release its channels first so a
                // handshake completing concurrently cannot wait for commands
                // owned by this same startup call.
                drop(commands_tx);
                drop(startup_rx);
                terminate_shared_process(&process);
                handoff_reaper(&process, reaper, Some(driver), retirement.clone());
                return Err(WorkerStartupError::Process(
                    retirement.finish_failure(error, Instant::now() + CLEANUP_TIMEOUT),
                ));
            }
            match startup_rx.recv_timeout(remaining_until(deadline).min(CANCELLATION_POLL_INTERVAL))
            {
                Err(mpsc::RecvTimeoutError::Timeout)
                    if Instant::now() < deadline || control.check().is_err() =>
                {
                    continue;
                }
                result => break result,
            }
        };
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
                control: control.clone(),
                process,
                stdin,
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
        progress: &mut dyn ImportProgressSink,
    ) -> Result<ImporterResponse, InvocationError> {
        self.control.check().map_err(InvocationError::Process)?;
        let deadline = self.control.deadline_for(timeout);
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.commands()
            .send(DriverCommand::Invoke {
                importer_id: importer_id.to_string(),
                request: Box::new(request.clone()),
                target: target.clone(),
                reply: reply_tx,
            })
            .map_err(|_| InvocationError::Transport(WorkerTransportError::DriverStopped))?;
        let mut request_id = None;
        let mut cancellation_sent = false;
        let mut cancel_deadline = None;
        loop {
            self.control.check().map_err(InvocationError::Process)?;
            if importer_id == "video" && progress.is_cancelled() {
                let end =
                    *cancel_deadline.get_or_insert_with(|| Instant::now() + REQUEST_CANCEL_GRACE);
                if Instant::now() >= end {
                    let error = acacia_process_supervisor::check_cancellation(
                        "import request",
                        None,
                        &|| true,
                    )
                    .expect_err("cancellation was requested");
                    return Err(InvocationError::RequestCanceled(error));
                }
            }
            if Instant::now() >= deadline {
                return Err(InvocationError::Transport(WorkerTransportError::TimedOut {
                    timeout,
                }));
            }
            if !cancellation_sent
                && progress.is_cancelled()
                && let Some(request_id) = request_id
            {
                // The driver has finished its framed Invoke write before it
                // announces this id, then blocks on the worker's independent
                // stdout pipe. The mutex keeps this thread's Cancel frame
                // whole while the driver reads responses, so sharing stdin
                // here cannot interleave protocol bytes.
                cancel_protocol(&self.stdin, request_id)?;
                cancellation_sent = true;
            }
            let remaining = remaining_until(deadline);
            let wait = remaining.min(CANCELLATION_POLL_INTERVAL);
            match reply_rx.recv_timeout(wait) {
                Ok(InvocationEvent::Started(started_request_id)) => {
                    if request_id.replace(started_request_id).is_some() {
                        return Err(InvocationError::Transport(WorkerTransportError::Protocol(
                            "import worker driver announced one invocation twice".to_string(),
                        )));
                    }
                }
                Ok(InvocationEvent::Progress(update)) => progress.report(update),
                Ok(InvocationEvent::Finished(result)) => return result,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    self.control.check().map_err(InvocationError::Process)?;
                    if Instant::now() >= deadline {
                        return Err(InvocationError::Transport(WorkerTransportError::TimedOut {
                            timeout,
                        }));
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(InvocationError::Transport(
                        WorkerTransportError::DriverStopped,
                    ));
                }
            }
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

    pub(super) fn terminate_and_wait(self) -> Result<(), String> {
        let retirement = self
            .retirement
            .as_ref()
            .expect("active process owns retirement")
            .clone();
        self.terminate();
        retirement.wait_until(Instant::now() + CLEANUP_TIMEOUT)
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

struct ReapCommand {
    driver: Option<JoinHandle<()>>,
    retirement: ProcessRetirement,
}

fn spawn_contained(executable: &Path) -> Result<SpawnedWorker, WorkerStartupError> {
    let mut command = Command::new(executable);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    let (mut child, containment) = ProcessContainment::spawn(&mut command).map_err(|error| {
        let stage = error.stage();
        let source = error.into_source();
        match stage {
            ProcessSpawnStage::Spawn => WorkerStartupError::Spawn {
                path: executable.to_path_buf(),
                source,
            },
            ProcessSpawnStage::Containment => WorkerStartupError::Containment {
                path: executable.to_path_buf(),
                source,
            },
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
        termination_error: None,
    }));
    Ok((process, stdin, stdout, process_id))
}

struct ProcessState {
    child: Child,
    containment: ProcessContainment,
    termination_requested: bool,
    termination_error: Option<String>,
}

fn terminate_shared_process(process: &SharedProcess) {
    let mut process = process
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if process.termination_requested {
        return;
    }
    process.termination_requested = true;
    if let Err(error) = process.containment.terminate() {
        process.termination_error = Some(format!("terminate import worker descendants: {error}"));
    }
    if !child_has_exited(&mut process.child).unwrap_or(false) {
        let _ = process.child.kill();
    }
}

fn terminate_child(child: &mut Child, containment: &ProcessContainment) {
    let _ = containment.terminate();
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
            finish_reaping(&process, command, Instant::now() + CLEANUP_TIMEOUT);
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
        finish_reaping(process, command, Instant::now() + CLEANUP_TIMEOUT);
    }
}

fn finish_reaping(process: &SharedProcess, command: ReapCommand, deadline: Instant) {
    let mut outcome = reap_shared_process_until(process, deadline);
    if let Some(driver) = command.driver {
        while !driver.is_finished() && Instant::now() < deadline {
            std::thread::sleep(PROCESS_POLL_INTERVAL);
        }
        if driver.is_finished() {
            if driver.join().is_err() {
                outcome = Err("import worker protocol driver panicked during cleanup".into());
            }
        } else {
            outcome =
                Err("import worker protocol driver retained a pipe after cleanup deadline".into());
        }
    }
    command.retirement.complete(outcome);
}

fn reap_shared_process_until(process: &SharedProcess, deadline: Instant) -> Result<(), String> {
    let mut reaped = false;
    loop {
        let mut state = process
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !reaped {
            match child_has_exited(&mut state.child) {
                Ok(true) => match state.child.wait() {
                    Ok(_) => reaped = true,
                    Err(error) if wait_error_means_reaped(&error) => reaped = true,
                    Err(error) => return Err(format!("reap import worker: {error}")),
                },
                Err(error) if wait_error_means_reaped(&error) => reaped = true,
                Err(error) => return Err(format!("inspect import worker exit: {error}")),
                Ok(false) => {}
            }
        }
        if reaped
            && state
                .containment
                .is_empty()
                .map_err(|error| format!("inspect import worker descendants: {error}"))?
        {
            return match &state.termination_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            };
        }
        drop(state);
        if Instant::now() >= deadline {
            return Err("import worker or its descendants survived the cleanup deadline".into());
        }
        std::thread::sleep(PROCESS_POLL_INTERVAL);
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
#[path = "../tests/worker/process/mod.rs"]
mod tests;

#[cfg(all(test, unix))]
#[path = "../tests/worker/process/cleanup.rs"]
mod cleanup_tests;
