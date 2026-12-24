use super::RequestOutcome;
use crate::{
    background_work::BackgroundWorkCoordinator,
    game_view_metrics::RenderBufferMetrics,
    live_response::{live_error_response, live_success_response},
    play_presentation::{PlayEntry, PlayPresentation},
};
use acacia_editor::{presentation::play::play_session_state_label, session::EditorSession};
use acacia_editor_protocol::{
    EditorHostRequest, EditorHostResponse, EditorHostValue,
    routes::{ApplicationRoute, PlayAction},
};

pub fn game_view_play(
    presentation: &PlayPresentation,
    background: &BackgroundWorkCoordinator,
    surface: Option<RenderBufferMetrics>,
    action: PlayAction,
) -> RequestOutcome {
    let status = match action {
        PlayAction::Enter => match presentation.enter_or_build(background, surface, None) {
            Ok(PlayEntry::Building(build)) => return RequestOutcome::began(build.result, build.job_id),
            Ok(PlayEntry::Entered(_)) => Ok(presentation.status()),
            Err(error) => Err(error),
        },
        _ => presentation.apply(surface, action),
    };
    match status {
        Ok(status) => live_success_response(serde_json::json!({
            "state": play_session_state_label(status.state), "playing": status.state.is_active(), "paused": status.state.is_paused(), "active": status.backend_active, "scriptsLoaded": status.scripts_loaded,
        })),
        Err(error) => play_error_response(presentation, &error.to_string()),
    }
    .into()
}

pub fn dispatch_play_application_route(
    presentation: &PlayPresentation,
    background: &BackgroundWorkCoordinator,
    surface: Option<RenderBufferMetrics>,
    route: ApplicationRoute,
    request: &EditorHostRequest,
) -> Option<RequestOutcome> {
    if !matches!(
        route,
        ApplicationRoute::EditorApplicationEnterPlayMode
            | ApplicationRoute::EditorApplicationPausePlayMode
            | ApplicationRoute::EditorApplicationStepFrame
            | ApplicationRoute::EditorApplicationExitPlayMode
    ) {
        return None;
    }
    let result = match route {
        ApplicationRoute::EditorApplicationEnterPlayMode => {
            let plan = request.arguments.get("plan").and_then(EditorHostValue::as_str);
            match presentation.enter_or_build(background, surface, plan) {
                Ok(PlayEntry::Building(build)) => {
                    return Some(RequestOutcome::began(build.result, build.job_id));
                }
                Ok(PlayEntry::Entered(command)) => Ok(command),
                Err(error) => Err(error.to_string()),
            }
        }
        ApplicationRoute::EditorApplicationPausePlayMode => presentation.pause().map_err(|error| error.to_string()),
        ApplicationRoute::EditorApplicationStepFrame => {
            let frames = request
                .arguments
                .get("frames")
                .and_then(EditorHostValue::as_u64)
                .unwrap_or(1)
                .max(1) as u32;
            presentation.step(surface, frames).map_err(|error| error.to_string())
        }
        ApplicationRoute::EditorApplicationExitPlayMode => presentation.exit().map_err(|error| error.to_string()),
        _ => unreachable!("play route was checked before presentation"),
    };
    let response = match result {
        Ok(command) => acacia_editor::host::command_response(command, None),
        Err(message) => play_error_response(presentation, &message),
    };
    Some(response.into())
}

fn play_error_response(presentation: &PlayPresentation, message: &str) -> EditorHostResponse {
    presentation.report_error(message);
    let mut response = live_error_response(message);
    response.refresh_hints.extend(["Console", "Project"].map(str::to_owned));
    response
}

pub fn game_view_input_state(session: &EditorSession) -> EditorHostResponse {
    let status = session.play_status();
    let playing = status.state.is_active();
    if !status.backend_active {
        return live_success_response(serde_json::json!({
            "playing": playing,
            "active": false,
            "scriptsLoaded": status.scripts_loaded,
            "keyboardDown": [],
            "keyboardHeld": [],
            "keyboardUp": [],
            "keyboardText": "",
            "mouseDown": [],
            "mouseHeld": [],
            "mouseUp": [],
            "mousePosition": [0.0, 0.0],
            "mouseDelta": [0.0, 0.0],
            "pendingEvents": 0,
        }));
    }
    match session.play_input_state() {
        Ok(input) => live_success_response(serde_json::json!({
            "playing": playing,
            "active": status.backend_active,
            "scriptsLoaded": status.scripts_loaded,
            "keyboardDown": input.keyboard_down,
            "keyboardHeld": input.keyboard_held,
            "keyboardUp": input.keyboard_up,
            "keyboardText": input.keyboard_text,
            "mouseDown": input.mouse_down,
            "mouseHeld": input.mouse_held,
            "mouseUp": input.mouse_up,
            "mousePosition": input.mouse_position,
            "mouseDelta": input.mouse_delta,
            "pendingEvents": input.pending_events,
        })),
        Err(err) => live_error_response(&format!("game view input state failed: {err}")),
    }
}

pub fn game_view_send_text(session: &mut EditorSession, text: &str) -> EditorHostResponse {
    if text.is_empty() {
        return live_error_response("GameView.SendText requires non-empty 'text'.");
    }
    if !session.play_session_state().is_active() {
        return live_error_response("GameView.SendText requires active PlayMode.");
    }
    match session.send_play_text(text) {
        Ok(_) => live_success_response(serde_json::json!({
            "queuedText": text,
            "playing": true,
        })),
        Err(err) => live_error_response(&format!("game view text input failed: {err}")),
    }
}

pub fn game_view_send_input(session: &mut EditorSession, keys: &[String]) -> EditorHostResponse {
    if !session.play_session_state().is_active() {
        return live_error_response("GameView.SendInput requires active PlayMode.");
    }
    match session.send_play_input(keys) {
        Ok(_) => live_success_response(serde_json::json!({
            "queuedKeys": keys,
            "playing": true,
        })),
        Err(err) => live_error_response(&format!("game view key input failed: {err}")),
    }
}
