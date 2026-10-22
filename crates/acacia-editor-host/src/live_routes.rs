use acacia_editor_protocol::routes::{
    route_spec, validate_live_arguments, LiveArguments, RouteBinding, RouteSpec,
};
use acacia_editor_protocol::EditorHostRequest;

pub enum ControlRoute {
    Live(LiveArguments),
    Host(&'static RouteSpec),
    Missing,
}

pub fn resolve_control_route(request: &EditorHostRequest) -> Result<ControlRoute, String> {
    let Some(spec) = route_spec(&request.api) else {
        return Ok(ControlRoute::Missing);
    };
    match spec.binding {
        RouteBinding::Host(_) => Ok(ControlRoute::Host(spec)),
        RouteBinding::Live(_) | RouteBinding::Override { .. } => {
            validate_live_arguments(spec, &request.arguments).map(ControlRoute::Live)
        }
    }
}

mod capture;
mod dispatch;
pub use dispatch::{dispatch_line, dispatch_request, LiveOutcome, RequestOutcome};
mod editor;
mod game_view;
pub use capture::{render_frame, LiveSurface};
pub use editor::{build_scripts, reload_scripts, scrub_timeline, select_asset, select_dock_panel};
pub use game_view::{
    dispatch_play_application_route, game_view_input_state, game_view_play, game_view_send_input,
    game_view_send_text,
};

#[cfg(test)]
#[path = "tests/live_routes.rs"]
mod tests;
