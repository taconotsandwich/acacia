use acacia_editor::host::EditorHost;
use acacia_editor_protocol::routes::{
    AssetsRoute, BuiltinRoute, LiveArguments, LiveRoute, ManagedEditorRoute, Route, RouteArgumentError, RouteSpec,
    route_spec, validate_argument_types, validate_live_arguments,
};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_scripting_tools::RouteScope;

use crate::editor_services::EditorServices;

/// The five editor `Commands.*` routes served by the host across C#, linked
/// package editors, and native plugins.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandsRoute {
    Execute,
    GetRegisteredCommands,
    Search,
    GetRegisteredMenuItems,
    GetRegisteredShortcuts,
}

/// What in an editor runs a route.
enum RouteHandler {
    /// The editor services.
    Live,
    /// The editor host, on the session.
    Host,
    /// Host-served extension commands routes across C#, linked Rust, and native providers.
    Commands(CommandsRoute),
    /// C# editor code.
    Managed,
    /// The session's board.
    Builtin(BuiltinRoute),
    /// A worker process of the `acacia` command line, under the build lease.
    Worker,
}

/// What in an editor runs the route, or `None` when no editor runs it.
fn route_handler(spec: &RouteSpec) -> Option<RouteHandler> {
    match spec.route {
        Route::Live(_) => Some(RouteHandler::Live),
        Route::ManagedEditor(ManagedEditorRoute::CommandsExecute) => {
            Some(RouteHandler::Commands(CommandsRoute::Execute))
        }
        Route::ManagedEditor(ManagedEditorRoute::CommandsGetRegisteredCommands) => {
            Some(RouteHandler::Commands(CommandsRoute::GetRegisteredCommands))
        }
        Route::ManagedEditor(ManagedEditorRoute::CommandsSearch) => Some(RouteHandler::Commands(CommandsRoute::Search)),
        Route::ManagedEditor(ManagedEditorRoute::CommandsGetRegisteredMenuItems) => {
            Some(RouteHandler::Commands(CommandsRoute::GetRegisteredMenuItems))
        }
        Route::ManagedEditor(ManagedEditorRoute::CommandsGetRegisteredShortcuts) => {
            Some(RouteHandler::Commands(CommandsRoute::GetRegisteredShortcuts))
        }
        Route::ManagedEditor(_) => Some(RouteHandler::Managed),
        Route::Builtin(route) => Some(RouteHandler::Builtin(route)),
        Route::Project(_) => Some(RouteHandler::Worker),
        _ => EditorHost::serves(spec).then_some(RouteHandler::Host),
    }
}

/// Whether `arguments` ask for work of a route the editor otherwise does itself
/// that only the command line can do. The editor bakes the scene it has open,
/// and imports named assets for the machine it runs on.
fn needs_worker(spec: &RouteSpec, request: &EditorHostRequest) -> bool {
    let given = |name: &str| {
        let value = request.arguments.get(name);
        value.is_some_and(|value| !matches!(value, EditorHostValue::Null))
    };
    match spec.route {
        Route::Live(LiveRoute::BakeSceneLighting) => given("scene"),
        Route::Assets(AssetsRoute::AssetsEditorAssetsImport) => {
            let of_the_command_line = ["target", "role", "source", "publishBaseline", "importCacheRetry"];
            !given("paths") || of_the_command_line.into_iter().any(given)
        }
        _ => false,
    }
}

/// Whether this editor serves the routes of `scope`. The command line runs the
/// Launcher routes, and only a headed editor has windows for a route to act on.
fn serves_scope(services: &EditorServices, scope: RouteScope) -> bool {
    match scope {
        RouteScope::Project | RouteScope::Session => true,
        RouteScope::Launcher => false,
        RouteScope::Window => !services.agentic_board.headless(),
    }
}

/// Whether this editor runs the route now. A C#-served route needs C# editor
/// code to be loaded.
pub(crate) fn serves(services: &EditorServices, spec: &RouteSpec) -> bool {
    serves_scope(services, spec.scope)
        && match route_handler(spec) {
            Some(
                RouteHandler::Live
                | RouteHandler::Host
                | RouteHandler::Commands(_)
                | RouteHandler::Builtin(_)
                | RouteHandler::Worker,
            ) => true,
            Some(RouteHandler::Managed) => services.uses_managed_extensions(),
            None => false,
        }
}

/// Why this editor refuses the route `name`, when it does not serve `scope`.
pub(crate) fn scope_refusal(services: &EditorServices, name: &str, scope: RouteScope) -> Option<String> {
    (!serves_scope(services, scope)).then(|| {
        format!(
            "'{name}' has the {} scope, which a headless editor does not serve",
            scope.as_str()
        )
    })
}

pub enum ControlRoute {
    Live(LiveArguments),
    Host(&'static RouteSpec),
    Commands(CommandsRoute),
    Managed,
    Builtin(BuiltinRoute),
    Worker(&'static RouteSpec),
    Missing,
}

pub fn resolve_control_route(request: &EditorHostRequest) -> Result<ControlRoute, RouteArgumentError> {
    let Some(spec) = route_spec(&request.api) else {
        return Ok(ControlRoute::Missing);
    };
    let handler = if needs_worker(spec, request) {
        Some(RouteHandler::Worker)
    } else {
        route_handler(spec)
    };
    match handler {
        Some(RouteHandler::Worker) => {
            validate_argument_types(spec, &request.arguments).map(|()| ControlRoute::Worker(spec))
        }
        Some(RouteHandler::Host) => Ok(ControlRoute::Host(spec)),
        Some(RouteHandler::Live) => validate_live_arguments(spec, &request.arguments).map(ControlRoute::Live),
        Some(RouteHandler::Commands(route)) => {
            validate_argument_types(spec, &request.arguments).map(|()| ControlRoute::Commands(route))
        }
        Some(RouteHandler::Managed) => {
            validate_argument_types(spec, &request.arguments).map(|()| ControlRoute::Managed)
        }
        Some(RouteHandler::Builtin(route)) => {
            validate_argument_types(spec, &request.arguments).map(|()| ControlRoute::Builtin(route))
        }
        None => Ok(ControlRoute::Missing),
    }
}

mod capture;
mod dispatch;
pub use dispatch::{LiveOutcome, RequestOutcome, RouteCaller, RouteWork, dispatch_line, dispatch_request};
mod editor;
mod game_view;
mod profiler;
pub use capture::{LiveSurface, render_frame};
pub use editor::{build_scripts, reload_scripts, scrub_timeline, select_asset, select_dock_panel};
pub use game_view::{
    dispatch_play_application_route, game_view_input_state, game_view_play, game_view_send_input, game_view_send_text,
};

#[cfg(test)]
#[path = "tests/live_routes.rs"]
mod tests;
