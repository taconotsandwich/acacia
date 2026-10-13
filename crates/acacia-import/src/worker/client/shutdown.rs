use super::*;
use acacia_process_supervisor::ProcessRunError;

const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);

impl WorkerSupervisor {
    pub(crate) fn shutdown(&self) -> Result<(), ProcessRunError> {
        let cleanup = self.shutdown_pool(self.control.check().is_err());
        match (self.control.check(), cleanup) {
            (Err(mut failure), cleanup) => {
                append_cleanup(&mut failure, cleanup);
                Err(failure)
            }
            (Ok(()), Err(detail)) => Err(ProcessRunError::cleanup_failure(
                "shut down project importers",
                &detail,
            )),
            (Ok(()), Ok(())) => Ok(()),
        }
    }

    pub(super) fn finish_failure(&self, mut failure: ProcessRunError) -> ProcessRunError {
        append_cleanup(&mut failure, self.shutdown_pool(true));
        failure
    }

    fn shutdown_pool(&self, force: bool) -> Result<(), String> {
        let processes = {
            let mut state = self
                .pool
                .state
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            state.closed = true;
            self.pool.available.notify_all();
            std::mem::take(&mut state.idle)
        };
        let graceful_deadline = self.control.deadline_for(self.config.shutdown_timeout());
        for process in processes {
            if force || self.control.check().is_err() {
                process.terminate();
            } else {
                process.shutdown_until(graceful_deadline);
            }
        }
        self.pool
            .wait_for_retirements(Instant::now() + CLEANUP_TIMEOUT)
    }
}

impl PoolShared {
    fn wait_for_retirements(&self, deadline: Instant) -> Result<(), String> {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        while state.workers != 0 {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(format!(
                    "{} import workers did not retire before cleanup deadline",
                    state.workers
                ));
            }
            state = self
                .available
                .wait_timeout(state, remaining)
                .unwrap_or_else(|error| error.into_inner())
                .0;
        }
        let retirements = state.retirements.clone();
        drop(state);
        let failures: Vec<_> = retirements
            .iter()
            .filter_map(|retirement| retirement.wait_until(deadline).err())
            .collect();
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("; "))
        }
    }
}

fn append_cleanup(failure: &mut ProcessRunError, cleanup: Result<(), String>) {
    if let Err(detail) = cleanup {
        failure.cleanup_complete = false;
        failure
            .stderr
            .extend_from_slice(format!("\nimporter cleanup: {detail}").as_bytes());
    }
}

#[cfg(test)]
#[path = "../../tests/worker/client/shutdown/mod.rs"]
mod tests;
