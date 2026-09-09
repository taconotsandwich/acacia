use std::{
    process::Command,
    sync::{atomic::AtomicBool, Arc},
    time::{Duration, Instant},
};

use acacia_process_supervisor::LineChannel;
use acacia_test::{
    FailureKind, TestFailure, TestSessionRequest, TestSessionResponse, WorkerRequest,
    WorkerRequestEnvelope, WorkerResponse, WorkerResponseEnvelope,
};

pub(crate) struct WorkerClient {
    channel: LineChannel,
    next_id: u64,
    closed: bool,
}

impl WorkerClient {
    pub(crate) fn spawn(
        image: &crate::TestImage,
        timeout: Duration,
        canceled: Arc<AtomicBool>,
        deadline: Instant,
    ) -> Result<Self, String> {
        if image.target != crate::TestTarget::Native {
            return Err("discovery requires a native application worker".into());
        }
        let executable = image
            .executable
            .as_ref()
            .ok_or("native image has no executable")?;
        let mut command = Command::new(executable);
        command.arg("--project-tests");
        let mut channel = LineChannel::spawn(&mut command, timeout)?;
        channel.set_cancellation(canceled);
        channel.set_deadline(deadline);
        Ok(Self {
            channel,
            next_id: 1,
            closed: false,
        })
    }

    pub(crate) fn begin_cleanup(&mut self) {
        self.channel
            .set_cancellation(Arc::new(AtomicBool::new(false)));
        self.channel
            .set_deadline(Instant::now() + Duration::from_secs(3));
    }

    pub(crate) fn test_session(
        &mut self,
        request: TestSessionRequest,
    ) -> Result<TestSessionResponse, TestFailure> {
        match self
            .exchange(WorkerRequest::Session(request))
            .map_err(infrastructure)?
        {
            WorkerResponse::Session(result) => result,
            response => Err(infrastructure(self.channel.retire(
                format!("unexpected test session response: {response:?}"),
                false,
            ))),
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
        let cleanup = self.channel.close(None).and_then(|status| {
            if status.is_some_and(|status| status.success()) {
                Ok(())
            } else {
                Err(format!("test worker did not exit successfully: {status:?}"))
            }
        });
        match (response, cleanup) {
            (Ok(()), cleanup) => cleanup,
            (Err(error), Ok(_)) => Err(error),
            (Err(error), Err(cleanup)) => Err(format!("{error}; cleanup: {cleanup}")),
        }
    }

    fn exchange(&mut self, request: WorkerRequest) -> Result<WorkerResponse, String> {
        let id = self.next_id;
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or("test request ID exhausted")?;
        let mut request = serde_json::to_string(&WorkerRequestEnvelope { id, request })
            .map_err(|error| error.to_string())?;
        request.push('\n');
        let (frame, complete) = self.channel.exchange(request)?;
        if !complete {
            return Err(self
                .channel
                .retire("truncated test worker response".to_owned(), false));
        }
        let response = serde_json::from_str::<WorkerResponseEnvelope>(&frame).map_err(|error| {
            self.channel
                .retire(format!("invalid test worker response: {error}"), false)
        })?;
        if response.id != Some(id) {
            return Err(self.channel.retire(
                format!(
                    "test response ID {:?} does not match request {id}",
                    response.id
                ),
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
        if !self.closed {
            let _ = self.channel.abort();
        }
    }
}
