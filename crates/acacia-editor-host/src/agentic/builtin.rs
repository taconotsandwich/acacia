//! The built-in tools: the routes every editor answers from its board, whatever
//! its project loads.

use super::*;
use acacia_editor_protocol::routes::{BuiltinRoute, Route, RouteSpec};

/// The built-in tool named `api`, when any thread can answer it.
fn off_thread_route(api: &str) -> Option<(&'static RouteSpec, BuiltinRoute)> {
    let spec = routes::route_spec(api).filter(|spec| spec.off_thread)?;
    match spec.route {
        Route::Builtin(route) => Some((spec, route)),
        _ => None,
    }
}

/// What a request asks that any thread can answer from the board.
pub(super) enum Question {
    Observe,
    /// A built-in tool through `run`, which answers with a job.
    Run(&'static RouteSpec, BuiltinRoute),
    /// A built-in tool by its own name, which answers with its result.
    Route(&'static RouteSpec, BuiltinRoute),
}

impl Question {
    pub(super) fn of(request: &EditorHostRequest) -> Option<Self> {
        let argument = |name| request.arguments.get(name);
        match routes::agentic_route(&request.api) {
            Some(routes::AgenticRoute::Observe) => Some(Self::Observe),
            Some(routes::AgenticRoute::Run) => {
                // Only the session thread knows the world's revision for
                // certain, and only it runs a batch in one tick.
                let guarded = argument("atomic") == Some(&EditorHostValue::Bool(true))
                    || argument("expectRevision").is_some_and(|revision| *revision != EditorHostValue::Null);
                if guarded {
                    return None;
                }
                off_thread_route(argument("operation")?.as_str()?).map(|(spec, route)| Self::Run(spec, route))
            }
            Some(routes::AgenticRoute::List) => None,
            None => off_thread_route(&request.api).map(|(spec, route)| Self::Route(spec, route)),
        }
    }

    pub(super) fn answer(
        self,
        board: &Board,
        snapshot: &EditorPanelSnapshot,
        request: &EditorHostRequest,
    ) -> Result<Value, RouteError> {
        match self {
            Self::Observe => board.observe(decode(request)?, open_project(snapshot).as_deref()),
            Self::Run(spec, route) => {
                let args: RunArguments = decode(request)?;
                if let Some(refusal) = Access::of(&args).refusal(&route_descriptor(spec)) {
                    return Err(refusal);
                }
                let args = args.calls()?.swap_remove(0).args;
                check_arguments(spec, &args)?;
                let value = answer(board, snapshot, route, args)?;
                Ok(match route {
                    BuiltinRoute::JobsCancel => value,
                    BuiltinRoute::JobsReadArtifact | BuiltinRoute::Status | BuiltinRoute::Close => {
                        already_over(spec.api, value)
                    }
                })
            }
            Self::Route(spec, route) => {
                let args = decode(request)?;
                check_arguments(spec, &args)?;
                answer(board, snapshot, route, args)
            }
        }
    }
}

/// What `route` answers on the session thread.
pub(super) fn answer_on_thread(
    services: &EditorServices,
    route: BuiltinRoute,
    args: Value,
) -> Result<Value, RouteError> {
    let snapshot = services.session().borrow().snapshot();
    answer(&services.agentic_board, &snapshot, route, args)
}

/// What `route` answers. Its arguments are checked against its spec by now.
fn answer(
    board: &Board,
    snapshot: &EditorPanelSnapshot,
    route: BuiltinRoute,
    args: Value,
) -> Result<Value, RouteError> {
    let project = open_project(snapshot);
    match route {
        BuiltinRoute::JobsCancel => board.cancel(args["jobId"].as_str().unwrap_or_default(), project.as_deref()),
        BuiltinRoute::JobsReadArtifact => JobStore::read_artifact(project.as_deref(), args),
        BuiltinRoute::Status => Ok(board.status(snapshot)),
        BuiltinRoute::Close => {
            board.request_close();
            Ok(json!({"closing":true}))
        }
    }
}

pub(super) fn open_project(snapshot: &EditorPanelSnapshot) -> Option<PathBuf> {
    (!snapshot.project_path.is_empty()).then(|| PathBuf::from(&snapshot.project_path))
}

/// The answer of a tool that belongs to no run: nothing to wait for or observe.
fn already_over(id: &str, value: Value) -> Value {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    json!(Job {
        job_id: JobId::from_text(id),
        label: id.to_owned(),
        status: JobStatus::Succeeded,
        progress_percent: 100,
        message: format!("Completed {id}."),
        cancellation_requested: false,
        result: Some(json!({"value":value})),
        queued_at_ms: now_ms,
        started_at_ms: Some(now_ms),
        duration_ms: Some(0.0),
    })
}
