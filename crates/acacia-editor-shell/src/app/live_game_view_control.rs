use acacia_editor::play::PlayModeBackend;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::game_view::{game_view_render_metrics_with_fallback, ViewportSurfaceMetrics};
use super::live_response::{live_error_json, live_success_json};
use super::live_route::PlayAction;
use super::play_runtime::{enter_play, exit_play, step_play_world};
use super::play_session::{
    play_can_step_one_state, play_session_state_label, set_play_session_state, PlaySessionState,
};
use super::viewport_surfaces::{
    game_view_size_from_surfaces, restore_viewport_authoring_surface, viewport_size_from_surfaces,
};
use super::{request_viewport_frames, LiveHandles, VIEWPORT_SINGLE_FRAME_REQUEST};

/// Drive the visible Game View play path over the wire. `enter`/`stop` reuse the
/// same `enter_play`/`exit_play` the Play/Stop button uses; `pause`, `resume`,
/// and `step` drive the same state machine the toolbar uses. Runtime snapshots
/// are applied to both PlayMode views. Viewport remains an authoring surface
/// with its own editor camera; Game View remains exact runtime camera output.
pub(super) fn live_game_view_play(
    window: &MainWindow,
    handles: &LiveHandles,
    action: PlayAction,
) -> String {
    let returning_to_authoring = matches!(action, PlayAction::Stop);
    let result = match action {
        PlayAction::Invalid => Err(
            "unknown Game View play action; expected state, enter, stop, pause, resume, or step"
                .to_string(),
        ),
        PlayAction::Enter => enter_play(
            window,
            &handles.host,
            &handles.play_backend,
            &handles.play_state,
            &handles.playing,
            &handles.paused,
            &handles.renderer,
            &handles.play_renderer,
            &handles.viewport_frame_requests,
            &handles.game_view_frame_requests,
            handles.project_root.as_path(),
        ),
        PlayAction::Stop => exit_play(
            window,
            &handles.host,
            &handles.play_backend,
            &handles.play_state,
            &handles.playing,
            &handles.paused,
            &handles.renderer,
            &handles.play_renderer,
            &handles.viewport_frame_requests,
            &handles.game_view_frame_requests,
        ),
        PlayAction::Pause => {
            if *handles.play_state.borrow() != PlaySessionState::Playing {
                Err("play session must be Playing before it can pause".to_string())
            } else {
                set_play_session_state(
                    window,
                    &handles.play_state,
                    &handles.playing,
                    &handles.paused,
                    PlaySessionState::Paused,
                );
                Ok(())
            }
        }
        PlayAction::Resume => {
            if *handles.play_state.borrow() != PlaySessionState::Paused {
                Err("play session must be Paused before it can resume".to_string())
            } else {
                set_play_session_state(
                    window,
                    &handles.play_state,
                    &handles.playing,
                    &handles.paused,
                    PlaySessionState::Playing,
                );
                Ok(())
            }
        }
        PlayAction::Step => live_step_game_view_once(window, handles),
        PlayAction::State => Ok(()),
    };
    match result {
        Ok(()) => {
            if returning_to_authoring {
                restore_viewport_authoring_surface(
                    window,
                    &handles.dock,
                    &handles.viewport_frame_requests,
                );
            }
            let playing = *handles.playing.borrow();
            let paused = *handles.paused.borrow();
            let state = *handles.play_state.borrow();
            let backend = handles.play_backend.borrow();
            let active = backend.is_active();
            let scripts_loaded = backend.scripts_loaded();
            live_success_json(serde_json::json!({
                "state": play_session_state_label(state),
                "playing": playing,
                "paused": paused,
                "active": active,
                "scriptsLoaded": scripts_loaded,
            }))
        }
        Err(err) => live_error_json(&err),
    }
}

fn live_step_game_view_once(window: &MainWindow, handles: &LiveHandles) -> Result<(), String> {
    if !play_can_step_one_state(*handles.play_state.borrow()) {
        return Err("play session must be Paused before it can step".to_string());
    }
    set_play_session_state(
        window,
        &handles.play_state,
        &handles.playing,
        &handles.paused,
        PlaySessionState::Stepping,
    );

    let result = (|| {
        let scale = window.window().scale_factor();
        let (world_width_logical, world_height_logical) = viewport_size_from_surfaces(window);
        let (play_width_logical, play_height_logical) = game_view_size_from_surfaces(window);
        let world_surface =
            ViewportSurfaceMetrics::from_logical(world_width_logical, world_height_logical, scale);
        let play_surface =
            ViewportSurfaceMetrics::from_logical(play_width_logical, play_height_logical, scale);
        let bridge = window.global::<EditorBridge>();
        let play_render_surface = game_view_render_metrics_with_fallback(
            play_surface,
            world_surface,
            bridge.get_game_view_profile_index(),
            scale,
        );

        let (stepped_frame, step_error) = step_play_world(
            window,
            &handles.play_backend,
            &handles.play_state,
            &handles.playing,
            &handles.paused,
            play_render_surface,
        );
        if let Some(err) = step_error {
            return Err(err);
        }
        if let Some(frame) = stepped_frame.as_ref() {
            handles
                .renderer
                .borrow_mut()
                .apply_runtime_snapshot(&frame.live, &frame.ui_canvases)
                .map_err(|err| format!("step viewport snapshot apply failed: {err}"))?;
            handles
                .play_renderer
                .borrow_mut()
                .apply_runtime_snapshot(&frame.live, &frame.ui_canvases)
                .map_err(|err| format!("step game view snapshot apply failed: {err}"))?;
        }
        request_viewport_frames(
            &handles.viewport_frame_requests,
            VIEWPORT_SINGLE_FRAME_REQUEST,
        );
        request_viewport_frames(
            &handles.game_view_frame_requests,
            VIEWPORT_SINGLE_FRAME_REQUEST,
        );
        Ok(())
    })();

    if *handles.play_state.borrow() == PlaySessionState::Stepping {
        set_play_session_state(
            window,
            &handles.play_state,
            &handles.playing,
            &handles.paused,
            PlaySessionState::Paused,
        );
    }
    result
}

pub(super) fn live_game_view_input_state(handles: &LiveHandles) -> String {
    let playing = *handles.playing.borrow();
    let backend = handles.play_backend.borrow();
    let active = backend.is_active();
    let scripts_loaded = backend.scripts_loaded();
    if !active {
        return live_success_json(serde_json::json!({
            "playing": playing,
            "active": false,
            "scriptsLoaded": scripts_loaded,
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
    match backend.input_debug_state() {
        Ok(input) => live_success_json(serde_json::json!({
            "playing": playing,
            "active": active,
            "scriptsLoaded": scripts_loaded,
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
        Err(err) => live_error_json(&format!("game view input state failed: {err}")),
    }
}

pub(super) fn live_game_view_send_text(handles: &LiveHandles, text: &str) -> String {
    if text.is_empty() {
        return live_error_json("GameView.SendText requires non-empty 'text'.");
    }
    if !*handles.playing.borrow() {
        return live_error_json("GameView.SendText requires active PlayMode.");
    }
    match handles.play_backend.borrow_mut().send_text(text) {
        Ok(()) => live_success_json(serde_json::json!({
            "queuedText": text,
            "playing": true,
        })),
        Err(err) => live_error_json(&format!("game view text input failed: {err}")),
    }
}

pub(super) fn live_game_view_send_input(handles: &LiveHandles, keys: &[String]) -> String {
    if !*handles.playing.borrow() {
        return live_error_json("GameView.SendInput requires active PlayMode.");
    }
    match handles.play_backend.borrow_mut().send_input(keys) {
        Ok(()) => live_success_json(serde_json::json!({
            "queuedKeys": keys,
            "playing": true,
        })),
        Err(err) => live_error_json(&format!("game view key input failed: {err}")),
    }
}
