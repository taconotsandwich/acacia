//! The Project routes a worker process does under the build lease.

use acacia_editor::host::command_response;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorJobId, EditorJobStatus, EditorRefreshHint,
};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    routes::{RouteKind, RouteSpec},
};
use serde_json::json;

use super::EditorServices;
use crate::live_routes::{RequestOutcome, RouteCaller};

impl EditorServices {
    /// Have the `acacia` command line do `spec`, whose work no editor links. A
    /// run follows the job. Code gets the job of a [`RouteKind::Job`] route, and
    /// waits here for the value of any other.
    pub(crate) fn project_route(
        &self,
        spec: &'static RouteSpec,
        request: &EditorHostRequest,
        caller: RouteCaller,
    ) -> RequestOutcome {
        let refuse = |message: &str| EditorHostResponse::error(EditorHostErrorKind::State, message).into();
        if self.project_root().is_none() {
            return refuse("No project is open.");
        }
        if self.shut_down.get() {
            return refuse("The editor has shut down.");
        }
        let Some(_claim) = self.claim_player_build() else {
            return refuse("A build is already running.");
        };
        let start = self
            .background
            .start_route(&mut self.session.borrow_mut(), spec, json!(request.arguments));
        match start.job_id {
            Some(job) if start.worker_started && caller == RouteCaller::Code && spec.kind != RouteKind::Job => {
                self.finished_route(spec, job).into()
            }
            job => RequestOutcome::began(start.result, job),
        }
    }

    /// Hold the session thread until `job` is over, and answer what it made.
    fn finished_route(&self, spec: &RouteSpec, job: EditorJobId) -> EditorHostResponse {
        // The worker waits for the id of its run, and the wait below lets no
        // later tick give it one.
        crate::agentic::jobs::run_of_session_job(self, job);
        self.session.borrow_mut().publish_snapshot();
        if let Err(error) = self.background.wait_route(&self.session, job) {
            return EditorHostResponse::error(EditorHostErrorKind::State, error);
        }
        let Some(job) = self.session.borrow().job(job) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "The project closed before this job finished",
            );
        };
        let hints = vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console];
        let value = job.result.map(EditorHostValue::from_json);
        let mut response = if job.status == EditorJobStatus::Succeeded {
            command_response(EditorCommandResult::succeeded(job.message, "project", hints), value)
        } else {
            let kind = job.error_kind.unwrap_or(EditorCommandErrorKind::State);
            EditorHostResponse {
                value,
                ..command_response(EditorCommandResult::failed(job.message, "project", kind, hints), None)
            }
        };
        for target in spec.refresh {
            let hint = format!("{target:?}");
            if !response.refresh_hints.contains(&hint) {
                response.refresh_hints.push(hint);
            }
        }
        response
    }
}
