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
mod tests {
    use super::*;

    #[test]
    fn failed_retirement_remains_visible_after_the_pool_becomes_idle() {
        let pool = Arc::new(PoolShared::new(1));
        let retirement = pool.retirement();
        retirement.defer();
        retirement.complete(Err("driver retained a pipe after root exit".into()));
        for _ in 0..2 {
            let error = pool.wait_for_retirements(Instant::now()).unwrap_err();
            assert!(error.contains("driver retained a pipe"));
        }
        let mut failure = acacia_process_supervisor::check_cancellation(
            "canceled between imports",
            None,
            &|| true,
        )
        .unwrap_err();
        append_cleanup(&mut failure, pool.wait_for_retirements(Instant::now()));
        assert!(!failure.cleanup_complete);
        assert_eq!(
            failure.kind,
            acacia_process_supervisor::ProcessRunErrorKind::Canceled
        );
        assert!(String::from_utf8_lossy(&failure.stderr).contains("driver retained a pipe"));
    }

    #[test]
    fn retirement_wait_is_bounded_when_an_active_request_never_returns() {
        let pool = Arc::new(PoolShared::new(1));
        let retirement = pool.retirement();
        let started = Instant::now();
        assert!(pool
            .wait_for_retirements(started + Duration::from_millis(40))
            .is_err());
        assert!(started.elapsed() < Duration::from_secs(1));
        retirement.complete(Ok(()));
        pool.wait_for_retirements(Instant::now()).unwrap();
    }
}
