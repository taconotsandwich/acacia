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
use acacia_scripting_tools::{AgenticProvider, RouteDescriptor, RouteError, RouteRequest, RouteScope};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::PathBuf;

mod access;
mod board;
mod builtin;
mod events;
pub(crate) mod jobs;
use access::Access;
pub(crate) use board::Board;
use builtin::{Question, open_project};
pub(crate) use events::Events;

fn decode<T: DeserializeOwned>(request: &EditorHostRequest) -> Result<T, RouteError> {
    serde_json::to_value(&request.arguments)
        .and_then(serde_json::from_value)
        .map_err(|error| RouteError::new("invalid_arguments", error.to_string()))
}

/// Refuses `args` that are not of the types `spec` declares.
fn check_arguments(spec: &routes::RouteSpec, args: &Value) -> Result<(), RouteError> {
    let request =
        request(spec.api, args.clone()).map_err(|error| RouteError::new("invalid_arguments", error.to_string()))?;
    routes::validate_argument_types(spec, &request.arguments)
        .map_err(|error| RouteError::new("invalid_arguments", error.to_string()))
}

/// The requests any thread can answer from the board, however busy the session
/// thread is. Nothing else is answered here.
pub(crate) fn answer_off_thread(
    board: &Board,
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    let question = Question::of(request)?;
    if let Some(target) = &request.target
        && let Err(error) = board.validate_target(open_project(snapshot).as_deref(), target)
    {
        return Some(EditorHostResponse::error(EditorHostErrorKind::State, error));
    }
    Some(response(question.answer(board, snapshot, request)))
}

/// What a built-in tool answers code that calls it by name on the session
/// thread.
pub(crate) fn dispatch_builtin(
    services: &EditorServices,
    route: routes::BuiltinRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    response(decode(request).and_then(|args| builtin::answer_on_thread(services, route, args)))
}

pub(crate) fn dispatch(
    services: &EditorServices,
    _metrics: EditorSurfaceMetrics,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    let route = routes::agentic_route(&request.api)?;
    let published = services.session().borrow().snapshot_handle().read();
    if let Some(response) = answer_off_thread(&services.agentic_board, &published.snapshot, request) {
        return Some(response);
    }
    Some(response(match route {
        routes::AgenticRoute::List => decode(request).and_then(|args| list(services, args)),
        routes::AgenticRoute::Run => decode(request).and_then(|args| jobs::submit(services, args)),
        routes::AgenticRoute::Observe => return None,
    }))
}

fn response(result: Result<Value, RouteError>) -> EditorHostResponse {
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
    fn call(&self, request: &RouteRequest) -> Result<Value, RouteError> {
        crate::managed_editor::invoke_startup_json("InvokeStartupRoutes", &json!(request).to_string())
            .map_err(|error| RouteError::new("provider_failed", error.to_string()))
    }
}

/// Rust tools, in a project's image or a linked package editor.
struct RustTools<'a> {
    services: &'a EditorServices,
    owner: ExtensionProvider,
}

impl AgenticProvider for RustTools<'_> {
    fn call(&self, request: &RouteRequest) -> Result<Value, RouteError> {
        self.services
            .call_rust_editor(self.owner, request.operation(), request.arguments())
            .map_err(|error| RouteError::new("provider_failed", error))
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
    /// The extension that owns the tool; none for a route of the engine.
    provider: Option<ExtensionProvider>,
}

fn tools(services: &EditorServices) -> Result<Vec<Tool>, RouteError> {
    let mut tools: Vec<_> = routes::route_specs()
        .filter(|spec| crate::live_routes::serves(services, spec))
        .map(|spec| Tool {
            descriptor: route_descriptor(spec),
            provider: None,
        })
        .collect();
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
        return Err(RouteError::new(
            "duplicate_tool",
            "A loaded extension conflicts with another tool name",
        ));
    }
    Ok(tools)
}

/// The refusal of an operation whose scope this editor does not serve.
fn wrong_scope(services: &EditorServices, operation: &str, scope: RouteScope) -> Option<RouteError> {
    crate::live_routes::scope_refusal(services, operation, scope).map(|refusal| RouteError::new("wrong_scope", refusal))
}

/// Why the operation is not one `run` accepts: its scope is one this editor
/// does not serve, or else what `message` says.
fn missing_tool(services: &EditorServices, operation: &str, message: String) -> RouteError {
    routes::route_spec(operation)
        .and_then(|spec| wrong_scope(services, operation, spec.scope))
        .unwrap_or_else(|| RouteError::new("missing_tool", message))
}

fn list(services: &EditorServices, args: ListArguments) -> Result<Value, RouteError> {
    let (served, refused): (Vec<_>, Vec<_>) = tools(services)?
        .into_iter()
        .partition(|tool| wrong_scope(services, &tool.descriptor.name, tool.descriptor.scope).is_none());
    list_tools(
        &args,
        served,
        |tool| &tool.descriptor,
        |operation| {
            refused
                .iter()
                .find(|tool| tool.descriptor.name == operation && args.caller.reaches(&tool.descriptor))
                .and_then(|tool| wrong_scope(services, operation, tool.descriptor.scope))
                .unwrap_or_else(|| missing_tool(services, operation, "No matching operation is loaded".into()))
        },
    )
}

#[cfg(test)]
#[path = "tests/agentic/mod.rs"]
pub(crate) mod tests;

pub(crate) fn validate_target(services: &EditorServices, target: &SessionTarget) -> Result<(), String> {
    services
        .agentic_board
        .validate_target(services.project_root().as_deref(), target)
}
