use acacia_editor_protocol::routes::PlayAction;
use acacia_editor_protocol::EditorHostResponse;

use crate::MainWindow;

use super::action_context::ActionContext;
use super::floating_windows::FloatingWindows;
use acacia_editor::presentation::play::play_session_state_label;
use acacia_editor_host::live_response::{live_error_response, live_success_response};
use acacia_editor_host::play_presentation::PlayPresentation;

/// Drive the visible Game View play path over the wire. `enter`/`stop` reuse the
/// same `enter_play`/`exit_play` the Play/Stop button uses; `pause`, `resume`,
/// and `step` drive the same state machine the toolbar uses. Runtime snapshots
/// are applied to both PlayMode views. Viewport remains an authoring surface
/// with its own editor camera; Game View remains exact runtime camera output.
pub(super) fn live_game_view_play(
    window: &MainWindow,
    presentation: &PlayPresentation,
    floating_windows: &FloatingWindows,
    action: PlayAction,
) -> EditorHostResponse {
    match super::play_actions::presentation::present(
        window,
        floating_windows,
        presentation,
        |play, surface| play.apply(surface, action),
    ) {
        Ok(status) => {
            let state = status.state;
            live_success_response(serde_json::json!({
                "state": play_session_state_label(state),
                "playing": state.is_active(),
                "paused": state.is_paused(),
                "active": status.backend_active,
                "scriptsLoaded": status.scripts_loaded,
            }))
        }
        Err(err) => live_error_response(&err.to_string()),
    }
}

pub(super) fn live_game_view_input_state(actions: &ActionContext) -> EditorHostResponse {
    let status = actions.session().borrow().play_status();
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
    match actions.session().borrow().play_input_state() {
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

pub(super) fn live_game_view_send_text(actions: &ActionContext, text: &str) -> EditorHostResponse {
    if text.is_empty() {
        return live_error_response("GameView.SendText requires non-empty 'text'.");
    }
    if !actions.session().borrow().play_session_state().is_active() {
        return live_error_response("GameView.SendText requires active PlayMode.");
    }
    match actions.session().borrow_mut().send_play_text(text) {
        Ok(_) => live_success_response(serde_json::json!({
            "queuedText": text,
            "playing": true,
        })),
        Err(err) => live_error_response(&format!("game view text input failed: {err}")),
    }
}

pub(super) fn live_game_view_send_input(
    actions: &ActionContext,
    keys: &[String],
) -> EditorHostResponse {
    if !actions.session().borrow().play_session_state().is_active() {
        return live_error_response("GameView.SendInput requires active PlayMode.");
    }
    match actions.session().borrow_mut().send_play_input(keys) {
        Ok(_) => live_success_response(serde_json::json!({
            "queuedKeys": keys,
            "playing": true,
        })),
        Err(err) => live_error_response(&format!("game view key input failed: {err}")),
    }
}
