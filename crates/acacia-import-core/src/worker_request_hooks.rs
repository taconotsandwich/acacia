use std::fmt;
use std::time::Duration;

use acacia_asset::{ImportExecuteRequest, ImporterRequest};

/// Why a worker request hook failed to clean up partial import outputs.
#[derive(Debug)]
pub enum WorkerRequestCleanupError {
    Io {
        action: &'static str,
        source: std::io::Error,
    },
    Hook(Box<dyn std::error::Error + Send + Sync>),
}

impl WorkerRequestCleanupError {
    pub fn hook(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Hook(Box::new(error))
    }
}

impl fmt::Display for WorkerRequestCleanupError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { action, source } => write!(formatter, "{action}: {source}"),
            Self::Hook(source) => fmt::Display::fmt(source, formatter),
        }
    }
}

impl std::error::Error for WorkerRequestCleanupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Hook(source) => Some(source.as_ref()),
        }
    }
}

pub struct WorkerRequestHook {
    importer_id: &'static str,
    timeout: fn(&ImportExecuteRequest) -> Option<Duration>,
    cleanup: fn(&ImportExecuteRequest) -> Result<(), WorkerRequestCleanupError>,
}

impl WorkerRequestHook {
    pub const fn new(
        importer_id: &'static str,
        timeout: fn(&ImportExecuteRequest) -> Option<Duration>,
        cleanup: fn(&ImportExecuteRequest) -> Result<(), WorkerRequestCleanupError>,
    ) -> Self {
        Self {
            importer_id,
            timeout,
            cleanup,
        }
    }
}

#[derive(Default)]
pub struct WorkerRequestHooks {
    hooks: Vec<WorkerRequestHook>,
}

impl WorkerRequestHooks {
    pub fn register(&mut self, hook: WorkerRequestHook) {
        assert!(
            !self
                .hooks
                .iter()
                .any(|registered| registered.importer_id == hook.importer_id),
            "worker request hook for importer `{}` registered twice",
            hook.importer_id,
        );
        self.hooks.push(hook);
    }

    pub fn timeout(&self, importer_id: &str, request: &ImporterRequest, fallback: Duration) -> Duration {
        let ImporterRequest::Execute(request) = request else {
            return fallback;
        };
        self.hooks
            .iter()
            .find(|hook| hook.importer_id == importer_id)
            .and_then(|hook| (hook.timeout)(request))
            .map_or(fallback, |timeout| fallback.min(timeout))
    }

    pub fn cleanup(&self, importer_id: &str, request: &ImporterRequest) -> Result<(), WorkerRequestCleanupError> {
        let ImporterRequest::Execute(request) = request else {
            return Ok(());
        };
        let Some(hook) = self.hooks.iter().find(|hook| hook.importer_id == importer_id) else {
            return Ok(());
        };
        (hook.cleanup)(request)
    }
}

#[cfg(test)]
#[path = "tests/worker_request_hooks/mod.rs"]
mod tests;
