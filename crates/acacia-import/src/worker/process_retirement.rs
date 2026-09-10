use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub(super) struct ProcessRetirement {
    state: Arc<Mutex<ProcessRetirementState>>,
}

impl ProcessRetirement {
    pub(super) fn new(callback: impl FnOnce() + Send + 'static) -> Self {
        Self {
            state: Arc::new(Mutex::new(ProcessRetirementState {
                callback: Some(Box::new(callback)),
                deferred: false,
                outcome: None,
            })),
        }
    }

    pub(super) fn defer(&self) {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .deferred = true;
    }

    pub(super) fn complete_if_owned(&self) {
        let callback = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if state.deferred {
                None
            } else {
                state.outcome = Some(Ok(()));
                state.callback.take()
            }
        };
        if let Some(callback) = callback {
            callback();
        }
    }

    pub(super) fn complete(&self, outcome: Result<(), String>) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.outcome = Some(outcome);
        let callback = state.callback.take();
        drop(state);
        if let Some(callback) = callback {
            callback();
        }
    }

    pub(super) fn wait_until(&self, deadline: Instant) -> Result<(), String> {
        loop {
            if let Some(outcome) = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .outcome
                .clone()
            {
                return outcome;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("import worker cleanup did not complete before its deadline".into());
            }
            std::thread::sleep(remaining.min(Duration::from_millis(5)));
        }
    }

    pub(super) fn finish_failure(
        &self,
        mut failure: acacia_process_supervisor::ProcessRunError,
        deadline: Instant,
    ) -> acacia_process_supervisor::ProcessRunError {
        if let Err(error) = self.wait_until(deadline) {
            failure.cleanup_complete = false;
            failure.stderr.extend_from_slice(error.as_bytes());
        }
        failure
    }
}

struct ProcessRetirementState {
    callback: Option<Box<dyn FnOnce() + Send>>,
    deferred: bool,
    outcome: Option<Result<(), String>>,
}
