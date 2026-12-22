use acacia_editor_protocol::EditorHostRequest;
use acacia_editor_protocol::routes::{
    LiveArguments, RouteArgumentError, RouteBinding, RouteScope, RouteSpec, route_spec, validate_argument_types,
    validate_live_arguments,
};

use crate::editor_services::EditorServices;

/// What in an editor runs a route.
enum RouteHandler {
    /// The editor services.
    Live,
    /// The editor host, on the session.
    Host,
    /// C# editor code.
    Managed,
}

/// What in an editor runs the route, or `None` when no editor runs it.
fn route_handler(spec: &RouteSpec) -> Option<RouteHandler> {
    match spec.binding {
        RouteBinding::Host(_) => Some(RouteHandler::Host),
        RouteBinding::Live(_) => Some(RouteHandler::Live),
        RouteBinding::Managed(_) => Some(RouteHandler::Managed),
        RouteBinding::Agentic(_) | RouteBinding::Cli => None,
    }
}

/// Whether this editor serves the routes of `scope`. Only a headed editor has
/// windows for a route to act on.
fn serves_scope(services: &EditorServices, scope: RouteScope) -> bool {
    match scope {
        RouteScope::Project | RouteScope::Launcher | RouteScope::Session => true,
        RouteScope::Window => !services.agentic_board.headless(),
    }
}

/// Whether this editor runs the route now. A C#-served route needs C# editor
/// code to be loaded.
pub(crate) fn serves(services: &EditorServices, spec: &RouteSpec) -> bool {
    serves_scope(services, spec.scope)
        && match route_handler(spec) {
            Some(RouteHandler::Live | RouteHandler::Host) => true,
            Some(RouteHandler::Managed) => services.uses_managed_extensions(),
            None => false,
        }
}

/// Why this editor refuses a route whose scope it does not serve.
pub(crate) fn scope_refusal(services: &EditorServices, api: &str) -> Option<String> {
    let spec = route_spec(api)?;
    (!serves_scope(services, spec.scope)).then(|| {
        format!(
            "'{api}' has the {} scope, which a headless editor does not serve",
            spec.scope.as_str()
        )
    })
}

pub enum ControlRoute {
    Live(LiveArguments),
    Host(&'static RouteSpec),
    Managed,
    Missing,
}

pub fn resolve_control_route(request: &EditorHostRequest) -> Result<ControlRoute, RouteArgumentError> {
    let Some(spec) = route_spec(&request.api) else {
        return Ok(ControlRoute::Missing);
    };
    match route_handler(spec) {
        Some(RouteHandler::Host) => Ok(ControlRoute::Host(spec)),
        Some(RouteHandler::Live) => validate_live_arguments(spec, &request.arguments).map(ControlRoute::Live),
        Some(RouteHandler::Managed) => {
            validate_argument_types(spec, &request.arguments).map(|()| ControlRoute::Managed)
        }
        None => Ok(ControlRoute::Missing),
    }
}

mod capture;
mod dispatch;
pub use dispatch::{LiveOutcome, RequestOutcome, dispatch_line, dispatch_request};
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
