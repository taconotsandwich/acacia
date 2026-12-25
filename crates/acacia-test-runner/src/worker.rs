use std::{
    collections::BTreeMap,
    path::Path,
    process::Command,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

use acacia_process_supervisor::LineChannel;
use acacia_test::{
    EvidenceRequest, EvidenceResponse, FailureKind, TestFailure, TestLog, TestResult, TestSessionRequest,
    TestSessionResponse, WorkerRequest, WorkerRequestEnvelope, WorkerResponse, WorkerResponseEnvelope,
};

/// How long a worker may take to start and to load the project, whichever test it is started for.
pub(crate) const STARTUP_TIMEOUT: Duration = Duration::from_secs(120);

pub(crate) struct WorkerClient {
    channel: LineChannel,
    next_id: u64,
    lease: Lease,
    closed: bool,
}

enum Lease {
    Native,
    Device(crate::device::DeviceLease),
    Browser(crate::browser::BrowserLease),
}
impl Lease {
    fn close(&mut self) -> Result<(), String> {
        match self {
            Self::Native => Ok(()),
            Self::Device(lease) => lease.close(),
            Self::Browser(lease) => lease.close(),
        }
    }
}

impl WorkerClient {
    /// Start a worker of `image`. A native one gets `environment` on top of the
    /// environment of this process.
    pub(crate) fn spawn(
        image: &crate::TestImage,
        device: Option<&str>,
        grant_microphone: bool,
        timeout: Duration,
        canceled: Arc<AtomicBool>,
        deadline: Instant,
        environment: &BTreeMap<String, String>,
    ) -> Result<Self, String> {
        let _span = tracing::info_span!(target: "acacia::test_runner", "test_worker_spawn").entered();
        if canceled.load(std::sync::atomic::Ordering::Acquire) {
            return Err("test worker startup canceled".into());
        }
        if Instant::now() >= deadline {
            return Err("test worker startup deadline expired".into());
        }
        let (mut channel, lease) = match image.target {
            crate::TestTarget::Native => {
                let executable = image.executable.as_ref().ok_or("native image has no executable")?;
                let mut command = Command::new(executable);
                acacia_paths::pipeline_cache::share_directory(&mut command);
                command.arg("--project-tests").envs(environment);
                (
                    LineChannel::spawn(&mut command, timeout).map_err(|error| error.to_string())?,
                    Lease::Native,
                )
            }
            crate::TestTarget::Web => {
                let (lease, socket) = crate::browser::BrowserLease::launch(&image.artifact, &canceled, deadline)?;
                (
                    LineChannel::over_socket(socket, timeout).map_err(|error| error.to_string())?,
                    Lease::Browser(lease),
                )
            }
            crate::TestTarget::Android | crate::TestTarget::IosSimulator => {
                let (lease, socket) =
                    crate::device::DeviceLease::launch(image, device, grant_microphone, &canceled, deadline)?;
                (
                    LineChannel::over_socket(socket, timeout).map_err(|error| error.to_string())?,
                    Lease::Device(lease),
                )
            }
        };
        channel.set_cancellation(canceled);
        channel.set_deadline(deadline);
        Ok(Self {
            channel,
            next_id: 1,
            lease,
            closed: false,
        })
    }

    /// What a browser's page wrote to its console, which no worker response carries.
    pub(crate) fn take_browser_console(&self) -> Vec<TestLog> {
        match &self.lease {
            Lease::Browser(lease) => lease.take_console(),
            Lease::Native | Lease::Device(_) => Vec::new(),
        }
    }

    pub(crate) fn is_remote(&self) -> bool {
        !matches!(self.lease, Lease::Native)
    }

    fn evidence(&mut self, request: EvidenceRequest) -> Result<EvidenceResponse, String> {
        match self.exchange(WorkerRequest::Evidence(request))? {
            WorkerResponse::Evidence(result) => result.map_err(|failure| failure.to_string()),
            response => Err(self
                .channel
                .retire(format!("unexpected evidence response: {response:?}"), false)),
        }
    }

    pub(crate) fn upload_baselines(&mut self, project: &Path) -> Result<(), String> {
        if self.is_remote() {
            crate::evidence::upload_baselines(project, &mut |request| self.evidence(request))?;
        }
        Ok(())
    }

    pub(crate) fn retain_evidence(
        &mut self,
        project: &Path,
        artifacts: &Path,
        update: bool,
        result: &mut TestResult,
    ) -> Result<(), String> {
        if self.is_remote() {
            self.channel.set_deadline(Instant::now() + Duration::from_secs(30));
            let retained = crate::evidence::retain_evidence(project, artifacts, update, result, &mut |request| {
                self.evidence(request)
            });
            self.begin_cleanup();
            retained?;
        }
        Ok(())
    }

    pub(crate) fn set_deadline(&mut self, deadline: Instant) {
        self.channel.set_deadline(deadline);
    }

    pub(crate) fn begin_cleanup(&mut self) {
        self.channel.set_cancellation(Arc::new(AtomicBool::new(false)));
        self.channel.set_deadline(Instant::now() + Duration::from_secs(3));
    }

    pub(crate) fn test_session(&mut self, request: TestSessionRequest) -> Result<TestSessionResponse, TestFailure> {
        match self.exchange(WorkerRequest::Session(request)).map_err(infrastructure)? {
            WorkerResponse::Session(result) => result,
            response => Err(infrastructure(
                self.channel
                    .retire(format!("unexpected test session response: {response:?}"), false),
            )),
        }
    }

    pub(crate) fn shutdown(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let response = self
            .exchange(WorkerRequest::Shutdown)
            .and_then(|response| match response {
                WorkerResponse::Stopped(result) => result.map_err(|error| error.to_string()),
                response => Err(format!("unexpected test shutdown response: {response:?}")),
            });
        let cleanup = self
            .channel
            .close(None)
            .map_err(|error| error.to_string())
            .and_then(|status| {
                if (self.is_remote() && status.is_none()) || status.is_some_and(|status| status.success()) {
                    Ok(())
                } else {
                    Err(format!("test worker did not exit successfully: {status:?}"))
                }
            });
        let platform = self.lease.close();
        let cleanup = match (cleanup, platform) {
            (Ok(()), result) | (result, Ok(())) => result,
            (Err(error), Err(platform)) => Err(format!("{error}; platform cleanup: {platform}")),
        };
        match (response, cleanup) {
            (Ok(()), cleanup) => cleanup,
            (Err(error), Ok(_)) => Err(error),
            (Err(error), Err(cleanup)) => Err(format!("{error}; cleanup: {cleanup}")),
        }
    }

    pub(crate) fn abort(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let process = self.channel.abort().map_err(|error| error.to_string());
        let platform = self.lease.close();
        match (process, platform) {
            (Ok(()), result) | (result, Ok(())) => result,
            (Err(process), Err(platform)) => Err(format!("{process}; platform cleanup: {platform}")),
        }
    }

    fn exchange(&mut self, request: WorkerRequest) -> Result<WorkerResponse, String> {
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).ok_or("test request ID exhausted")?;
        let mut request =
            serde_json::to_string(&WorkerRequestEnvelope { id, request }).map_err(|error| error.to_string())?;
        request.push('\n');
        let (frame, complete) = self.channel.exchange(request).map_err(|error| error.to_string())?;
        if !complete {
            return Err(self.channel.retire("truncated test worker response".to_owned(), false));
        }
        let response = serde_json::from_str::<WorkerResponseEnvelope>(&frame).map_err(|error| {
            self.channel
                .retire(format!("invalid test worker response: {error}"), false)
        })?;
        if response.id != Some(id) {
            return Err(self.channel.retire(
                format!("test response ID {:?} does not match request {id}", response.id),
                false,
            ));
        }
        Ok(response.response)
    }
}

fn infrastructure(error: String) -> TestFailure {
    TestFailure::new(FailureKind::Infrastructure, error)
}

impl Drop for WorkerClient {
    fn drop(&mut self) {
        let _ = self.abort();
    }
}
