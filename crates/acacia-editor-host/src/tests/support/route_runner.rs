//! A stand-in for the `acacia` command line's Project routes.

use std::sync::{Arc, mpsc::Receiver};

use acacia_editor::project::{BuildCancelHandle, RouteWorker, RouteWorkerError};
use acacia_editor_protocol::jobs::JobId;
use serde_json::Value;

use crate::builds::RouteRunner;

struct FixtureRunner<F>(F);

/// A runner that does each route with `work` and starts no process.
pub(crate) fn fixture_runner<F>(work: F) -> Arc<dyn RouteRunner>
where
    F: Fn(
            &RouteWorker,
            &Receiver<JobId>,
            &BuildCancelHandle,
            &mut dyn FnMut(String),
        ) -> Result<Value, RouteWorkerError>
        + Send
        + Sync
        + 'static,
{
    Arc::new(FixtureRunner(work))
}

/// How a worker ends that says only why it failed.
pub(crate) fn failed(message: impl Into<String>) -> RouteWorkerError {
    RouteWorkerError::RouteFailed {
        message: message.into(),
        value: None,
    }
}

impl<F> RouteRunner for FixtureRunner<F>
where
    F: Fn(
            &RouteWorker,
            &Receiver<JobId>,
            &BuildCancelHandle,
            &mut dyn FnMut(String),
        ) -> Result<Value, RouteWorkerError>
        + Send
        + Sync,
{
    fn prepare(&self, project: &str, api: &'static str, arguments: Value) -> Result<RouteWorker, RouteWorkerError> {
        Ok(RouteWorker {
            project_dir: project.into(),
            acacia_bin: "unused-fixture-cli".into(),
            api,
            arguments,
        })
    }

    fn run(
        &self,
        worker: &RouteWorker,
        run: &Receiver<JobId>,
        cancel: &BuildCancelHandle,
        output: &mut dyn FnMut(String),
    ) -> Result<Value, RouteWorkerError> {
        (self.0)(worker, run, cancel, output)
    }
}
