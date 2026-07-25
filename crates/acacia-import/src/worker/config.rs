use std::num::NonZeroUsize;
use std::time::Duration;
#[cfg(any(test, feature = "import-worker-fixtures"))]
use std::time::Instant;

const DEFAULT_STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const DEFAULT_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorkerPoolConfig {
    max_workers: NonZeroUsize,
    startup_timeout: Duration,
    acquire_timeout: Duration,
    request_timeout: Duration,
    shutdown_timeout: Duration,
}

impl WorkerPoolConfig {
    #[cfg(any(test, feature = "import-worker-fixtures"))]
    pub fn new(
        max_workers: NonZeroUsize,
        startup_timeout: Duration,
        acquire_timeout: Duration,
        request_timeout: Duration,
        shutdown_timeout: Duration,
    ) -> Result<Self, WorkerPoolConfigError> {
        for (field, duration) in [
            ("startup_timeout", startup_timeout),
            ("acquire_timeout", acquire_timeout),
            ("request_timeout", request_timeout),
            ("shutdown_timeout", shutdown_timeout),
        ] {
            if duration.is_zero() {
                return Err(WorkerPoolConfigError::ZeroDuration { field });
            }
            if Instant::now().checked_add(duration).is_none() {
                return Err(WorkerPoolConfigError::DurationOverflow { field });
            }
        }
        Ok(Self {
            max_workers,
            startup_timeout,
            acquire_timeout,
            request_timeout,
            shutdown_timeout,
        })
    }

    pub const fn max_workers(self) -> NonZeroUsize {
        self.max_workers
    }

    pub const fn startup_timeout(self) -> Duration {
        self.startup_timeout
    }

    pub const fn acquire_timeout(self) -> Duration {
        self.acquire_timeout
    }

    pub const fn request_timeout(self) -> Duration {
        self.request_timeout
    }

    pub const fn shutdown_timeout(self) -> Duration {
        self.shutdown_timeout
    }
}

impl Default for WorkerPoolConfig {
    fn default() -> Self {
        Self {
            max_workers: std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN),
            startup_timeout: DEFAULT_STARTUP_TIMEOUT,
            acquire_timeout: DEFAULT_ACQUIRE_TIMEOUT,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            shutdown_timeout: DEFAULT_SHUTDOWN_TIMEOUT,
        }
    }
}

#[cfg(any(test, feature = "import-worker-fixtures"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum WorkerPoolConfigError {
    #[error("worker pool `{field}` must be greater than zero")]
    ZeroDuration { field: &'static str },
    #[error("worker pool `{field}` exceeds the platform deadline range")]
    DurationOverflow { field: &'static str },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configuration_rejects_unbounded_zero_deadlines() {
        let error = WorkerPoolConfig::new(
            NonZeroUsize::MIN,
            Duration::ZERO,
            Duration::from_secs(1),
            Duration::from_secs(1),
            Duration::from_secs(1),
        )
        .unwrap_err();

        assert_eq!(
            error,
            WorkerPoolConfigError::ZeroDuration {
                field: "startup_timeout",
            }
        );
    }
}
