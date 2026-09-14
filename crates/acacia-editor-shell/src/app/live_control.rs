use acacia_editor::{host::EditorHost, protocol};
use acacia_editor_protocol::{
    routes::{
        route_spec, validate_live_arguments, ApplicationRoute, HostRoute, LauncherRoute,
        LiveArguments, RouteBinding, RouteSpec,
    },
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

use crate::MainWindow;

use super::action_context::ActionContext;
use super::apply_refresh;
use super::floating_windows::FloatingWindows;
use super::live_capture::{live_render_frame, LiveSurface};
use super::live_editor_control::{
    live_build_scripts, live_dock_select_panel, live_reload_scripts, live_select_asset,
};
use super::live_game_view_control::{
    live_game_view_input_state, live_game_view_play, live_game_view_send_input,
    live_game_view_send_text,
};
use super::live_timeline_control::live_timeline_scrub;
use super::play_session::sync_play_session_state;
use acacia_editor_host::play_presentation::PlayPresentation;

pub(super) struct LiveDispatcher {
    host: EditorHost,
    actions: ActionContext,
}

impl LiveDispatcher {
    pub(super) fn new(host: EditorHost, actions: ActionContext) -> Self {
        Self { host, actions }
    }
}

pub(super) enum ControlRoute {
    Live(LiveArguments),
    Host(&'static RouteSpec),
    Missing,
}

pub(super) fn dispatch_visible_host_route(
    window: &MainWindow,
    dispatcher: &LiveDispatcher,
    spec: &'static RouteSpec,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let route = match validate_visible_host_route(&dispatcher.host, spec, request) {
        Ok(route) => route,
        Err(response) => return response,
    };
    match route {
        HostRoute::Application(route) => dispatch_visible_play_route(
            window,
            dispatcher.actions.play_presentation(),
            dispatcher.actions.ui().floating_windows(),
            route,
            request,
        )
        .unwrap_or_else(|| {
            dispatcher.host.dispatch_spec(
                &mut dispatcher.actions.session().borrow_mut(),
                spec,
                request,
            )
        }),
        HostRoute::Launcher(
            route @ (LauncherRoute::LauncherLauncherOpenProject
            | LauncherRoute::LauncherLauncherCreateProject),
        ) => dispatcher.actions.project_windows().dispatch_host_route(
            route,
            &dispatcher.actions.session().borrow(),
            request,
        ),
        _ => dispatcher.host.dispatch_spec(
            &mut dispatcher.actions.session().borrow_mut(),
            spec,
            request,
        ),
    }
}

pub(super) fn validate_visible_host_route(
    host: &EditorHost,
    spec: &'static RouteSpec,
    request: &EditorHostRequest,
) -> Result<HostRoute, EditorHostResponse> {
    host.validate_request_spec(spec, request)
}

fn dispatch_visible_play_route(
    window: &MainWindow,
    presentation: &PlayPresentation,
    floating_windows: &FloatingWindows,
    route: ApplicationRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    if !matches!(
        route,
        ApplicationRoute::EditorApplicationEnterPlayMode
            | ApplicationRoute::EditorApplicationPausePlayMode
            | ApplicationRoute::EditorApplicationStepFrame
            | ApplicationRoute::EditorApplicationExitPlayMode
    ) {
        return None;
    }
    let result = super::play_actions::presentation::present(
        window,
        floating_windows,
        presentation,
        |play, surface| match route {
            ApplicationRoute::EditorApplicationEnterPlayMode => {
                play.enter(surface).map_err(|error| error.to_string())
            }
            ApplicationRoute::EditorApplicationPausePlayMode => play.pause(),
            ApplicationRoute::EditorApplicationStepFrame => {
                let frames = request
                    .arguments
                    .get("frames")
                    .and_then(EditorHostValue::as_u64)
                    .unwrap_or(1)
                    .max(1) as u32;
                play.step(surface, frames)
            }
            ApplicationRoute::EditorApplicationExitPlayMode => play.exit(),
            _ => unreachable!("play route was checked before presentation"),
        },
    );
    Some(match result {
        Ok(command) => acacia_editor::host::command_response(command, None),
        Err(message) => EditorHostResponse::error(EditorHostErrorKind::State, message),
    })
}

pub(super) fn resolve_control_route(request: &EditorHostRequest) -> Result<ControlRoute, String> {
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

pub(super) fn control_dispatch_on_ui(
    window: &MainWindow,
    dispatcher: &LiveDispatcher,
    line: &str,
) -> String {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let request = match acacia_editor_protocol::decode_request(line) {
            Ok(request) => request,
            Err(err) => {
                return protocol::session_line_from_response(EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!("Invalid editor host request JSON: {err}"),
                ))
                .json
            }
        };
        let response = match resolve_control_route(&request) {
            Ok(ControlRoute::Live(arguments)) => {
                dispatch_live_arguments(window, dispatcher, arguments)
            }
            Ok(ControlRoute::Host(spec)) => {
                dispatch_visible_host_route(window, dispatcher, spec, &request)
            }
            Ok(ControlRoute::Missing) => EditorHost::missing_route(&request.api),
            Err(error) => EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, error),
        };
        let outcome = protocol::session_line_from_response(response);
        sync_play_session_state(
            window,
            dispatcher.actions.ui().floating_windows(),
            dispatcher.actions.session().borrow().play_session_state(),
        );
        apply_refresh(window, &dispatcher.actions, &outcome.hints);
        outcome.json
    }))
    .unwrap_or_else(|_| protocol::session_error_json("live editor request panicked"))
}

fn dispatch_live_arguments(
    window: &MainWindow,
    dispatcher: &LiveDispatcher,
    arguments: LiveArguments,
) -> EditorHostResponse {
    let actions = &dispatcher.actions;
    match arguments {
        LiveArguments::ViewportRenderFrame { width, height } => {
            live_render_frame(window, actions, LiveSurface::Viewport, width, height)
        }
        LiveArguments::GameViewRenderFrame { width, height } => {
            live_render_frame(window, actions, LiveSurface::GameView, width, height)
        }
        LiveArguments::GameViewPlay(action) => live_game_view_play(
            window,
            actions.play_presentation(),
            actions.ui().floating_windows(),
            action,
        ),
        LiveArguments::GameViewSendText(text) => live_game_view_send_text(actions, &text),
        LiveArguments::GameViewSendInput(keys) => live_game_view_send_input(actions, &keys),
        LiveArguments::GameViewInputState => live_game_view_input_state(actions),
        LiveArguments::DockSelectPanel(panel) => live_dock_select_panel(window, actions, &panel),
        LiveArguments::BuildScripts => live_build_scripts(window, actions),
        LiveArguments::ReloadScripts => live_reload_scripts(window, actions),
        LiveArguments::SelectAsset(path) => live_select_asset(window, actions, &path),
        LiveArguments::TimelineScrub(action) => live_timeline_scrub(window, actions, action),
    }
}
