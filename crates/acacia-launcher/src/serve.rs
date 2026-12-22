//! What the open launcher app answers on its route socket: the verbs `list`,
//! `run` and `observe` over the routes of the Launcher scope, which
//! [`routes::dispatch`] runs over a [`LauncherStore`], and the Focus route,
//! which only the open app serves.
//!
//! Every Launcher route ends before `run` answers, the start of an editor once
//! that is ready, so each run is answered with its finished job, and the last
//! few are kept for `observe`.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::task::Waker;
use std::time::Instant;

use acacia_editor_protocol::agentic::{
    ListArguments, ObserveArguments, RunArguments, list_tools, not_for_agents, read_only_refusal,
    request as agentic_request, route_descriptor,
};
use acacia_editor_protocol::jobs::{Job, JobId, JobStatus, duration_ms, new_session_id};
use acacia_editor_protocol::routes::{
    AgenticRoute, LauncherRoute, Route, RouteKind, RouteSpec, agentic_route, api, route_spec, route_specs,
    validate_argument_types,
};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, decode_request,
    encode_response_or_fallback, session_error_json,
};
use acacia_scripting_tools::RouteError;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::routes;
use crate::store::LauncherStore;

/// Finished jobs `observe` can still find.
const KEPT_JOBS: usize = 64;

/// What the routes asked of the app's window since it last looked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LauncherRequests {
    /// Bring the window forward.
    pub focus: bool,
    /// Read the projects again: a route changed what the launcher keeps.
    pub rescan: bool,
}

/// The requests the routes left for the app, and the waker that tells the app
/// to look at them.
pub(crate) struct Requests {
    focus: AtomicBool,
    rescan: AtomicBool,
    waker: Option<Waker>,
}

impl Requests {
    pub(crate) fn new(waker: Option<Waker>) -> Self {
        Self {
            focus: AtomicBool::new(false),
            rescan: AtomicBool::new(false),
            waker,
        }
    }

    fn raise(&self, focus: bool) {
        self.rescan.store(true, Ordering::Release);
        if focus {
            self.focus.store(true, Ordering::Release);
        }
        if let Some(waker) = &self.waker {
            waker.wake_by_ref();
        }
    }

    pub(crate) fn take(&self) -> LauncherRequests {
        LauncherRequests {
            focus: self.focus.swap(false, Ordering::AcqRel),
            rescan: self.rescan.swap(false, Ordering::AcqRel),
        }
    }
}

#[derive(Default)]
struct Jobs {
    next: u64,
    kept: VecDeque<Job>,
}

/// Answers the socket's request lines for one open launcher app.
pub(crate) struct SocketRoutes {
    store: LauncherStore,
    requests: std::sync::Arc<Requests>,
    session: String,
    jobs: Mutex<Jobs>,
}

impl SocketRoutes {
    pub(crate) fn new(store: LauncherStore, requests: std::sync::Arc<Requests>) -> Self {
        // The launcher links no package editor, so the registry holds only
        // the routes of the engine.
        acacia_editor_protocol::ensure_editor_registry_with(|_| {});
        Self {
            store,
            requests,
            session: new_session_id(),
            jobs: Mutex::new(Jobs::default()),
        }
    }

    /// The reply line to one request line. Setting `stop`, which the launcher
    /// does as it closes, ends a run that waits for an editor.
    pub(crate) fn answer(&self, line: &str, stop: &AtomicBool) -> String {
        let request = match decode_request(line) {
            Ok(request) => request,
            Err(error) => return session_error_json(&format!("Invalid launcher request JSON: {error}")),
        };
        let answer = match agentic_route(&request.api) {
            Some(AgenticRoute::List) => decode(&request).and_then(|args| self.list(args)),
            Some(AgenticRoute::Run) => decode(&request).and_then(|args| self.run(args, stop)),
            Some(AgenticRoute::Observe) => decode(&request).and_then(|args| self.observe(args)),
            _ => {
                return session_error_json(&format!(
                    "'{}' is not accepted on the launcher socket, which answers {}, {} and {}; \
                     call a route through '{}'",
                    request.api,
                    api::AGENTIC_LIST,
                    api::AGENTIC_RUN,
                    api::AGENTIC_OBSERVE,
                    api::AGENTIC_RUN,
                ));
            }
        };
        encode_response_or_fallback(&response(answer))
    }

    fn list(&self, args: ListArguments) -> Result<Value, RouteError> {
        list_tools(
            &args,
            launcher_specs().map(|(spec, _)| route_descriptor(spec)).collect(),
            |tool| tool,
            missing_tool,
        )
    }

    fn run(&self, args: RunArguments, stop: &AtomicBool) -> Result<Value, RouteError> {
        if args.batch.is_some() || args.atomic || args.expect_revision.is_some() {
            return Err(RouteError::new(
                "invalid_arguments",
                "The launcher runs one operation at a time: no batch, atomic or expectRevision",
            ));
        }
        let (read_only, caller) = (args.read_only, args.caller);
        let Some(call) = args.calls()?.pop() else {
            return Err(RouteError::new("invalid_arguments", "Supply operation with args"));
        };
        let (spec, route) = launcher_spec(&call.operation)?;
        if !caller.reaches(&route_descriptor(spec)) {
            return Err(not_for_agents(&call.operation));
        }
        if read_only && spec.kind != RouteKind::Query {
            return Err(read_only_refusal(&call.operation));
        }
        let request = agentic_request(&call.operation, call.args)
            .map_err(|error| RouteError::new("invalid_arguments", error.to_string()))?;
        validate_argument_types(spec, &request.arguments)
            .map_err(|error| RouteError::new("invalid_arguments", error.to_string()))?;
        let queued_at_ms = unix_time_ms();
        let started = Instant::now();
        let response = self.execute(spec, route, &request, stop);
        let (status, message, result) = match response.error {
            None => (
                JobStatus::Succeeded,
                format!("Completed {}.", call.operation),
                json!({"value": response.value}),
            ),
            Some(error) => (
                JobStatus::Failed,
                error.message.clone(),
                json!({"failed": true, "error": error}),
            ),
        };
        let mut jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
        jobs.next += 1;
        let job = Job {
            job_id: JobId::new(&self.session, jobs.next),
            label: call.operation,
            status,
            progress_percent: 100,
            message,
            cancellation_requested: false,
            result: Some(result),
            queued_at_ms,
            started_at_ms: Some(queued_at_ms),
            duration_ms: Some(duration_ms(started.elapsed())),
        };
        if jobs.kept.len() == KEPT_JOBS {
            jobs.kept.pop_front();
        }
        jobs.kept.push_back(job.clone());
        Ok(json!(job))
    }

    fn execute(
        &self,
        spec: &RouteSpec,
        route: LauncherRoute,
        request: &EditorHostRequest,
        stop: &AtomicBool,
    ) -> EditorHostResponse {
        match route {
            LauncherRoute::LauncherFocus => {
                self.requests.raise(true);
                EditorHostResponse::success(None)
            }
            route => {
                let response = routes::dispatch(&self.store, route, request, stop);
                if spec.kind != RouteKind::Query && response.is_success() {
                    self.requests.raise(false);
                }
                response
            }
        }
    }

    /// Every job already ended, so a page carries no events, only the job
    /// asked for.
    fn observe(&self, args: ObserveArguments) -> Result<Value, RouteError> {
        args.bounded_limit()?;
        if let Some(cursor) = &args.cursor
            && cursor
                .rsplit_once(':')
                .is_none_or(|(session, _)| session != self.session)
        {
            return Err(RouteError::new(
                "session_changed",
                "The cursor belongs to another launcher; start observing without a cursor",
            ));
        }
        let mut page = json!({
            "events": [],
            "cursor": format!("{}:0", self.session),
            "gap": false,
            "oldestSequence": 1,
            "hasMore": false,
        });
        if let Some(id) = &args.job_id {
            let jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
            let job = jobs.kept.iter().find(|job| job.job_id.as_str() == id).ok_or_else(|| {
                RouteError::new(
                    "missing_job",
                    "This launcher no longer retains that job; it may have expired",
                )
            })?;
            page["job"] = json!(job);
        }
        Ok(page)
    }
}

/// The routes of the Launcher scope with the route each runs.
fn launcher_specs() -> impl Iterator<Item = (&'static RouteSpec, LauncherRoute)> {
    route_specs().filter_map(|spec| match spec.route {
        Route::Launcher(route) => Some((spec, route)),
        _ => None,
    })
}

fn launcher_spec(operation: &str) -> Result<(&'static RouteSpec, LauncherRoute), RouteError> {
    launcher_specs()
        .find(|(spec, _)| spec.api == operation)
        .ok_or_else(|| missing_tool(operation))
}

fn missing_tool(operation: &str) -> RouteError {
    match route_spec(operation) {
        Some(spec) => RouteError::new(
            "wrong_scope",
            format!(
                "'{operation}' has the {} scope, which the launcher does not serve",
                spec.scope.as_str()
            ),
        ),
        None => RouteError::new("missing_tool", format!("No operation '{operation}' is loaded")),
    }
}

fn unix_time_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn decode<T: DeserializeOwned>(request: &EditorHostRequest) -> Result<T, RouteError> {
    serde_json::to_value(&request.arguments)
        .and_then(serde_json::from_value)
        .map_err(|error| RouteError::new("invalid_arguments", error.to_string()))
}

fn response(answer: Result<Value, RouteError>) -> EditorHostResponse {
    match answer {
        Ok(value) => EditorHostResponse::success(Some(EditorHostValue::from_json(value))),
        Err(error) => {
            let mut response = EditorHostResponse::error(EditorHostErrorKind::State, error.to_string());
            response.value = Some(EditorHostValue::from_json(json!({"error": error})));
            response
        }
    }
}

#[cfg(test)]
#[path = "tests/serve/mod.rs"]
mod tests;
