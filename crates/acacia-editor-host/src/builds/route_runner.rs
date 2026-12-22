use super::*;
use std::cell::RefCell;
use std::sync::mpsc::{Receiver, RecvTimeoutError};

/// How the build lease has the `acacia` command line do a Project route.
pub(crate) trait RouteRunner: Send + Sync {
    fn prepare(&self, project: &str, api: &'static str, arguments: Value) -> Result<RouteWorker, RouteWorkerError>;

    /// Run the route as the work of the run whose id `run` hands over, and
    /// answer the value it made.
    fn run(
        &self,
        worker: &RouteWorker,
        run: &Receiver<JobId>,
        cancel: &BuildCancelHandle,
        output: &mut dyn FnMut(String),
    ) -> Result<Value, RouteWorkerError>;
}

pub(super) struct CommandRouteRunner;

impl RouteRunner for CommandRouteRunner {
    fn prepare(&self, project: &str, api: &'static str, arguments: Value) -> Result<RouteWorker, RouteWorkerError> {
        project::prepare_route_worker(project, api, arguments)
    }

    fn run(
        &self,
        worker: &RouteWorker,
        run: &Receiver<JobId>,
        cancel: &BuildCancelHandle,
        output: &mut dyn FnMut(String),
    ) -> Result<Value, RouteWorkerError> {
        worker.run(&await_run(run, cancel)?, cancel, output)
    }
}

/// The id of the run a job works for, once the session has given it one.
pub(super) fn await_run(run: &Receiver<JobId>, cancel: &BuildCancelHandle) -> Result<JobId, RouteWorkerError> {
    loop {
        if cancel.is_cancelled() {
            return Err(RouteWorkerError::Cancelled);
        }
        match run.recv_timeout(WORKER_POLL) {
            Ok(id) => return Ok(id),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(RouteWorkerError::Cancelled),
        }
    }
}

impl BuildService {
    /// Hold the session thread until the route `job_id` runs is over and the
    /// lease is free again.
    pub(crate) fn wait_route(
        &mut self,
        session: &RefCell<EditorSession>,
        job_id: EditorJobId,
        mut imports: Option<&mut crate::import_watcher::ImportWatcher>,
    ) -> Result<(), String> {
        while self.owns(job_id, BuildKind::Route) {
            if let Some(watcher) = imports.as_mut() {
                watcher.advance_build_handoff(&mut session.borrow_mut());
            }
            let message = match self.route_rx.recv_timeout(WORKER_POLL) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(error) => return Err(error.to_string()),
            };
            self.apply_route_message(&mut session.borrow_mut(), &mut BuildCompletions::default(), message);
        }
        Ok(())
    }

    /// [`Self::wait_route`] for a player build, and its report.
    pub(crate) fn wait_player(
        &mut self,
        session: &RefCell<EditorSession>,
        job_id: EditorJobId,
        imports: Option<&mut crate::import_watcher::ImportWatcher>,
    ) -> Result<PlayerBuildReport, String> {
        self.wait_route(session, job_id, imports)?;
        self.player_builds
            .iter()
            .position(|(id, _)| *id == Some(job_id))
            .map(|index| self.player_builds.remove(index).1)
            .ok_or_else(|| "The requested player build has no completion report".into())
    }
}

#[cfg(test)]
impl BuildService {
    pub(crate) fn set_route_runner(&mut self, runner: std::sync::Arc<dyn RouteRunner>) {
        self.runner = runner;
    }
}
