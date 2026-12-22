use crate::{
    editor_services::EditorServices, managed_editor::ExtensionProvider, render_coordinator::tick::EditorSurfaceMetrics,
};
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    agentic::*,
    jobs::{Job, JobId, JobStatus, JobStore},
    routes,
};
use acacia_scripting_tools::{AgenticError, AgenticProvider, RouteDescriptor, RouteRequest, RouteScope};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::PathBuf;

#[cfg(feature = "acacia-agent")]
mod agent;
mod board;
mod events;
pub(crate) mod jobs;
pub(crate) use board::Board;
pub(crate) use events::Events;

fn decode<T: DeserializeOwned>(request: &EditorHostRequest) -> Result<T, AgenticError> {
    serde_json::to_value(&request.arguments)
        .and_then(serde_json::from_value)
        .map_err(|error| AgenticError::new("invalid_arguments", error.to_string()))
}

/// The requests any thread can answer from the board, however busy the session
/// thread is. Nothing else is answered here.
pub(crate) fn answer_off_thread(
    board: &Board,
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    let route = routes::agentic_route(&request.api)?;
    let operation = (route == routes::AgenticRoute::Run)
        .then(|| request.arguments.get("operation")?.as_str())
        .flatten();
    let direct = matches!(
        operation,
        Some(
            routes::api::EDITOR_SESSION_JOBS_CANCEL
                | routes::api::PROJECT_JOBS_READ_ARTIFACT
                | routes::api::EDITOR_SESSION_STATUS
        )
    );
    if !direct && !matches!(route, routes::AgenticRoute::Observe | routes::AgenticRoute::Session) {
        return None;
    }
    let project = (!snapshot.project_path.is_empty()).then(|| PathBuf::from(&snapshot.project_path));
    if let Some(target) = &request.target
        && let Err(error) = board.validate_target(project.as_deref(), target)
    {
        return Some(EditorHostResponse::error(EditorHostErrorKind::State, error));
    }
    Some(response(match route {
        routes::AgenticRoute::Observe => decode(request).and_then(|args| board.observe(args, project.as_deref())),
        routes::AgenticRoute::Session => serde_json::to_value(board.session(project))
            .map_err(|error| AgenticError::new("internal_error", error.to_string())),
        routes::AgenticRoute::Run => decode::<RunArguments>(request).and_then(|args| {
            let read_only = args.read_only;
            let call = args.args.unwrap_or(Value::Null);
            match operation {
                Some(name @ routes::api::EDITOR_SESSION_JOBS_CANCEL) if read_only => Err(jobs::read_only_refusal(name)),
                Some(routes::api::EDITOR_SESSION_JOBS_CANCEL) => jobs::cancel_call(board, call, project.as_deref()),
                Some(name @ routes::api::EDITOR_SESSION_STATUS) => Ok(already_over(name, board.status(snapshot))),
                _ => {
                    let artifact = call["artifact"].as_str().unwrap_or_default().to_owned();
                    JobStore::read_artifact(project.as_deref(), call).map(|page| already_over(&artifact, page))
                }
            }
        }),
        routes::AgenticRoute::List | routes::AgenticRoute::Stop => return None,
    }))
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

pub(crate) fn dispatch(
    services: &EditorServices,
    _metrics: EditorSurfaceMetrics,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    let published = services.session().borrow().snapshot_handle().read();
    if let Some(response) = answer_off_thread(&services.agentic_board, &published.snapshot, request) {
        return Some(response);
    }
    let route = routes::agentic_route(&request.api)?;
    Some(response(match route {
        routes::AgenticRoute::List => decode(request).and_then(|args| list(services, args)),
        routes::AgenticRoute::Run => decode(request).and_then(|args| jobs::submit(services, args)),
        routes::AgenticRoute::Stop if services.agentic_board.headless() => {
            services.agentic_jobs.borrow_mut().cancel_all();
            services.agentic_stop.set(true);
            Ok(json!({"stopping":true}))
        }
        routes::AgenticRoute::Stop | routes::AgenticRoute::Observe | routes::AgenticRoute::Session => return None,
    }))
}

fn response(result: Result<Value, AgenticError>) -> EditorHostResponse {
    match result {
        Ok(value) => {
            let failed = value["failed"] == true;
            let mut response = EditorHostResponse::success(Some(EditorHostValue::from_json(value)));
            if failed {
                response.error = Some(acacia_editor_protocol::EditorHostError {
                    kind: EditorHostErrorKind::State,
                    message: "Operation failed; see result for details".into(),
                });
            }
            response
        }
        Err(error) => {
            let mut response = EditorHostResponse::error(EditorHostErrorKind::State, error.to_string());
            response.value = Some(EditorHostValue::from_json(json!({"error":error})));
            response
        }
    }
}

/// C# tools, reached through the managed startup session.
struct ManagedTools;

impl AgenticProvider for ManagedTools {
    fn call(&self, request: &RouteRequest) -> Result<Value, AgenticError> {
        crate::managed_editor::invoke_startup_json("InvokeStartupRoutes", &json!(request).to_string())
            .map_err(|error| AgenticError::new("provider_failed", error.to_string()))
    }
}

/// Rust tools, in a project's image or a linked package editor.
struct RustTools<'a> {
    services: &'a EditorServices,
    owner: ExtensionProvider,
}

impl AgenticProvider for RustTools<'_> {
    fn call(&self, request: &RouteRequest) -> Result<Value, AgenticError> {
        self.services
            .call_rust_editor(self.owner, request.operation(), request.arguments())
            .map_err(|error| AgenticError::new("provider_failed", error))
    }
}

/// The one place the runner learns which language owns a tool.
fn provider(services: &EditorServices, owner: ExtensionProvider) -> Box<dyn AgenticProvider + '_> {
    #[cfg(test)]
    if let Some(stub) = services.agentic_test_provider.borrow().clone() {
        return Box::new(tests::Stubbed(stub));
    }
    match owner {
        ExtensionProvider::CoreClr => Box::new(ManagedTools),
        owner => Box::new(RustTools { services, owner }),
    }
}

/// One operation `list` names and `run` accepts, when this editor serves its
/// scope.
struct Tool {
    descriptor: RouteDescriptor,
    /// The extension that owns the tool; none for a route of the engine or a
    /// tool every session has.
    provider: Option<ExtensionProvider>,
}

impl Tool {
    fn listed(&self, schema: bool) -> Value {
        let tool = &self.descriptor;
        if schema {
            json!(tool)
        } else {
            json!({"name":tool.name,"description":tool.description,"scope":tool.scope,"kind":tool.kind})
        }
    }
}

fn tools(services: &EditorServices) -> Result<Vec<Tool>, AgenticError> {
    let builtin = |descriptor| Tool {
        descriptor,
        provider: None,
    };
    let mut tools: Vec<_> = routes::route_specs()
        .filter(|spec| crate::live_routes::serves(services, spec))
        .map(|spec| builtin(route_descriptor(spec)))
        .collect();
    tools.push(builtin(jobs::cancel_descriptor()));
    tools.push(builtin(jobs::artifact_descriptor()));
    tools.push(builtin(jobs::status_descriptor()));
    let mut owners = services.rust_providers();
    if services.uses_managed_extensions() {
        owners.push(ExtensionProvider::CoreClr);
    }
    for owner in owners {
        let declared = provider(services, owner).list()?;
        tools.extend(declared.into_iter().map(|descriptor| Tool {
            descriptor,
            provider: Some(owner),
        }));
    }
    tools.sort_by(|a, b| a.descriptor.name.cmp(&b.descriptor.name));
    if tools
        .windows(2)
        .any(|pair| pair[0].descriptor.name == pair[1].descriptor.name)
    {
        return Err(AgenticError::new(
            "duplicate_tool",
            "A loaded extension conflicts with another tool name",
        ));
    }
    Ok(tools)
}

/// The refusal of an operation whose scope this editor does not serve.
fn wrong_scope(services: &EditorServices, operation: &str, scope: RouteScope) -> Option<AgenticError> {
    crate::live_routes::scope_refusal(services, operation, scope)
        .map(|refusal| AgenticError::new("wrong_scope", refusal))
}

/// Why the operation is not one `run` accepts: its scope is one this editor
/// does not serve, or else what `message` says.
fn missing_tool(services: &EditorServices, operation: &str, message: String) -> AgenticError {
    routes::route_spec(operation)
        .and_then(|spec| wrong_scope(services, operation, spec.scope))
        .unwrap_or_else(|| AgenticError::new("missing_tool", message))
}

fn list(services: &EditorServices, args: ListArguments) -> Result<Value, AgenticError> {
    let limit = args.limit.unwrap_or(DEFAULT_LIST_LIMIT);
    if !(1..=MAX_LIST_LIMIT).contains(&limit) {
        return Err(AgenticError::new(
            "invalid_arguments",
            format!("limit must be 1–{MAX_LIST_LIMIT}"),
        ));
    }
    let tools = tools(services)?;
    #[cfg(feature = "acacia-agent")]
    let tools = tools
        .into_iter()
        .filter(|tool| agent::reaches(args.caller, &tool.descriptor));
    let (tools, refused): (Vec<_>, Vec<_>) = tools
        .into_iter()
        .filter(|tool| {
            let tool = &tool.descriptor;
            args.operation.as_ref().is_none_or(|name| name == &tool.name)
                && args.query.as_ref().is_none_or(|query| {
                    let query = query.to_lowercase();
                    tool.name.to_lowercase().contains(&query) || tool.description.to_lowercase().contains(&query)
                })
        })
        .partition(|tool| wrong_scope(services, &tool.descriptor.name, tool.descriptor.scope).is_none());
    if let Some(operation) = &args.operation
        && tools.is_empty()
    {
        return Err(refused
            .first()
            .and_then(|tool| wrong_scope(services, operation, tool.descriptor.scope))
            .unwrap_or_else(|| missing_tool(services, operation, "No matching operation is loaded".into())));
    }
    let total = tools.len();
    let page: Vec<_> = tools
        .iter()
        .skip(args.offset)
        .take(limit)
        .map(|tool| tool.listed(args.schema))
        .collect();
    let next = args.offset.saturating_add(page.len());
    Ok(json!({
        "tools": page,
        "total": total,
        "nextOffset": (next < total).then_some(next),
        "registryFingerprint": routes::registry_fingerprint(),
    }))
}

#[cfg(test)]
#[path = "tests/agentic/mod.rs"]
pub(crate) mod tests;

pub(crate) fn validate_target(services: &EditorServices, target: &SessionTarget) -> Result<(), String> {
    services
        .agentic_board
        .validate_target(services.project_root().as_deref(), target)
}
