use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::ImportPreparationControl;
use acacia_asset::{
    ImportProgressSink, ImportTarget, ImporterCatalog, ImporterRequest, ImporterResponse,
};
use acacia_import_protocol::{ImportFailure, WorkerInitialization};

use super::config::WorkerPoolConfig;
use super::failure;
use super::process::{WorkerLaunchIdentity, WorkerProcess};
use super::process_error::{InvocationError, WorkerStartupError};
use super::process_retirement::ProcessRetirement;

mod shutdown;

pub(crate) struct WorkerSupervisor {
    control: ImportPreparationControl,
    launch: WorkerLaunchIdentity,
    initialization: WorkerInitialization,
    catalog: ImporterCatalog,
    config: WorkerPoolConfig,
    pool: Arc<PoolShared>,
}

impl WorkerSupervisor {
    pub(crate) fn start(
        executable: &Path,
        initialization: &WorkerInitialization,
        config: WorkerPoolConfig,
        control: ImportPreparationControl,
    ) -> Result<(Self, ImporterCatalog), WorkerStartupError> {
        let pool = Arc::new(PoolShared::new(1));
        let (process, catalog, launch) = WorkerProcess::start(
            executable,
            initialization,
            config.startup_timeout(),
            None,
            pool.retirement(),
            &control,
        )?;
        pool.state
            .lock()
            .expect("new worker pool state cannot be poisoned")
            .idle
            .push(process);
        Ok((
            Self {
                control,
                launch,
                initialization: initialization.clone(),
                catalog: catalog.clone(),
                config,
                pool,
            },
            catalog,
        ))
    }

    pub(crate) fn invoke(
        &self,
        importer_id: &str,
        request: ImporterRequest,
        progress: &mut dyn ImportProgressSink,
    ) -> Result<ImporterResponse, ImportFailure> {
        let target = self.initialization.target();
        if let Some(message) = invocation_contract_error(importer_id, &request, target) {
            return Err(failure::invalid_invocation(
                target,
                importer_id,
                &request,
                message,
            ));
        }
        let mut process = self
            .checkout()
            .map_err(|error| checkout_failure(target, importer_id, &request, error))?;
        let timeout = request_timeout(importer_id, &request, self.config.request_timeout());
        match process.invoke(importer_id, &request, target, timeout, progress) {
            Err(InvocationError::Process(error)) => {
                process.terminate();
                let mut error = self.finish_failure(error);
                if error.cleanup_complete
                    && let Err(detail) = cleanup_request(importer_id, &request)
                {
                    error.cleanup_complete = false;
                    error.stderr.extend_from_slice(detail.as_bytes());
                }
                Err(failure::unavailable(target, importer_id, &request, &error).with_process(error))
            }
            Err(InvocationError::RequestCanceled(mut error)) => {
                if let Err(detail) = process
                    .terminate_and_wait()
                    .and_then(|()| cleanup_request(importer_id, &request))
                {
                    error.cleanup_complete = false;
                    error.stderr.extend_from_slice(detail.as_bytes());
                }
                Err(failure::unavailable(target, importer_id, &request, &error).with_process(error))
            }
            Ok(response) => {
                self.checkin(process);
                Ok(response)
            }
            Err(InvocationError::Remote(remote)) => {
                self.checkin(process);
                Err(remote)
            }
            Err(InvocationError::Transport(error)) => {
                if let Err(detail) = process
                    .terminate_and_wait()
                    .and_then(|()| cleanup_request(importer_id, &request))
                {
                    let cleanup = acacia_process_supervisor::ProcessRunError::cleanup_failure(
                        &error.to_string(),
                        &detail,
                    );
                    return Err(
                        failure::unavailable(target, importer_id, &request, &cleanup)
                            .with_process(cleanup),
                    );
                }
                if error.timed_out() {
                    Err(failure::timed_out(target, importer_id, &request, error))
                } else {
                    Err(failure::unavailable(target, importer_id, &request, error))
                }
            }
        }
    }

    pub(crate) fn capacity(&self) -> usize {
        self.config.max_workers().get()
    }

    fn checkout(&self) -> Result<WorkerProcess, CheckoutError> {
        let started = Instant::now();
        loop {
            self.control
                .check()
                .map_err(|error| CheckoutError::Process(self.finish_failure(error)))?;
            let mut state = self
                .pool
                .state
                .lock()
                .map_err(|error| CheckoutError::State(error.to_string()))?;
            if state.closed {
                return Err(CheckoutError::State(
                    "import worker pool has shut down".into(),
                ));
            }
            if let Some(process) = state.idle.pop() {
                drop(state);
                if process.is_running() {
                    return Ok(process);
                }
                process.terminate();
                continue;
            }
            if state.workers < self.capacity() {
                state.workers += 1;
                drop(state);
                return self.start_reserved_worker();
            }
            let remaining = self
                .config
                .acquire_timeout()
                .saturating_sub(started.elapsed());
            if remaining.is_zero() {
                return Err(CheckoutError::TimedOut {
                    timeout: self.config.acquire_timeout(),
                });
            }
            let (next, timeout) = self
                .pool
                .available
                .wait_timeout(state, remaining.min(Duration::from_millis(10)))
                .map_err(|error| CheckoutError::State(error.to_string()))?;
            if timeout.timed_out()
                && next.idle.is_empty()
                && started.elapsed() >= self.config.acquire_timeout()
            {
                return Err(CheckoutError::TimedOut {
                    timeout: self.config.acquire_timeout(),
                });
            }
        }
    }

    fn start_reserved_worker(&self) -> Result<WorkerProcess, CheckoutError> {
        let started = WorkerProcess::start(
            self.launch.executable(),
            &self.initialization,
            self.config.startup_timeout(),
            Some(&self.launch),
            self.pool.retirement(),
            &self.control,
        );
        let (process, catalog, _) = match started {
            Ok(started) => started,
            Err(WorkerStartupError::Process(error)) => {
                return Err(CheckoutError::Process(self.finish_failure(error)));
            }
            Err(error) => return Err(CheckoutError::Startup(error)),
        };
        if catalog != self.catalog {
            process.terminate();
            return Err(CheckoutError::CatalogMismatch);
        }
        Ok(process)
    }

    fn checkin(&self, process: WorkerProcess) {
        match self.pool.state.lock() {
            Ok(mut state) => {
                if state.closed {
                    drop(state);
                    process.terminate();
                    return;
                }
                state.idle.push(process);
                self.pool.available.notify_one();
            }
            Err(poisoned) => {
                drop(poisoned.into_inner());
                process.terminate();
            }
        }
    }
}

fn request_timeout(importer_id: &str, request: &ImporterRequest, fallback: Duration) -> Duration {
    #[cfg(feature = "acacia-video")]
    if importer_id == "video"
        && let ImporterRequest::Execute(request) = request
        && let Some(timeout) = acacia_video_import::video_work::timeout(request.settings())
    {
        return fallback.min(timeout);
    }
    let _ = (importer_id, request);
    fallback
}

fn cleanup_request(importer_id: &str, request: &ImporterRequest) -> Result<(), String> {
    #[cfg(feature = "acacia-video")]
    if importer_id == "video"
        && let ImporterRequest::Execute(request) = request
    {
        acacia_video_import::video_work::cleanup(request)
            .map_err(|error| format!("remove partial video import: {error}"))?;
    }
    let _ = (importer_id, request);
    Ok(())
}

impl Drop for WorkerSupervisor {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

struct PoolShared {
    state: Mutex<PoolState>,
    available: Condvar,
}

impl PoolShared {
    fn new(workers: usize) -> Self {
        Self {
            state: Mutex::new(PoolState {
                idle: Vec::new(),
                workers,
                closed: false,
                retirements: Vec::new(),
            }),
            available: Condvar::new(),
        }
    }

    fn retirement(self: &Arc<Self>) -> ProcessRetirement {
        let pool = Arc::downgrade(self);
        let retirement = ProcessRetirement::new(move || {
            let Some(pool) = pool.upgrade() else {
                return;
            };
            let mut state = pool
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.workers = state.workers.saturating_sub(1);
            pool.available.notify_all();
        });
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .retirements
            .push(retirement.clone());
        retirement
    }
}

struct PoolState {
    idle: Vec<WorkerProcess>,
    workers: usize,
    closed: bool,
    retirements: Vec<ProcessRetirement>,
}

#[derive(Debug, thiserror::Error)]
enum CheckoutError {
    #[error(transparent)]
    Process(acacia_process_supervisor::ProcessRunError),
    #[error("worker pool did not provide a process within {timeout:?}")]
    TimedOut { timeout: Duration },
    #[error("failed to start a replacement import worker: {0}")]
    Startup(WorkerStartupError),
    #[error("replacement import worker returned a different importer catalog")]
    CatalogMismatch,
    #[error("worker pool state is poisoned: {0}")]
    State(String),
}

fn checkout_failure(
    target: &ImportTarget,
    importer_id: &str,
    request: &ImporterRequest,
    error: CheckoutError,
) -> ImportFailure {
    if let CheckoutError::Process(process)
    | CheckoutError::Startup(WorkerStartupError::Process(process)) = error
    {
        return failure::unavailable(target, importer_id, request, &process).with_process(process);
    }
    let timed_out = match &error {
        CheckoutError::TimedOut { .. } => true,
        CheckoutError::Startup(startup) => startup.timed_out(),
        CheckoutError::CatalogMismatch | CheckoutError::State(_) | CheckoutError::Process(_) => {
            false
        }
    };
    if timed_out {
        failure::timed_out(target, importer_id, request, error)
    } else {
        failure::unavailable(target, importer_id, request, error)
    }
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
