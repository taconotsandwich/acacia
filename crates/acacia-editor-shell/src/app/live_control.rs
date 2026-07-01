use std::time::Duration;

use base64::Engine as _;

use acacia_editor::play::PlayModeBackend;
use acacia_editor::protocol;
use acacia_editor::service::{EditorCommandStatus, EditorJobId};
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::game_view::{game_view_render_metrics_with_fallback, ViewportSurfaceMetrics};
use super::live_response::{encode_png, live_error_json, live_success_json};
use super::live_route::{parse_live_route, LiveRoute, LiveSurface, PlayAction};
use super::play_runtime::{enter_play, exit_play, step_play_world};
use super::play_session::{
    play_can_step_one_state, play_session_state_label, set_play_session_state, PlaySessionState,
};
use super::script_build::{
    reload_visible_play_scripts, script_reload_mode_label, start_build_scripts_job,
};
use super::viewport_surfaces::{
    game_view_size_from_surfaces, restore_viewport_authoring_surface,
    sync_viewport_context_from_dock, viewport_size_from_surfaces,
};
use super::{
    apply_refresh, request_viewport_frames, summarize, LiveHandles, VIEWPORT_SINGLE_FRAME_REQUEST,
};
#[cfg(feature = "editor-package-acacia-timeline")]
use super::{REFLECT, VIEWPORT_SETTLE_FRAME_REQUESTS};

/// Run one live-control request line on the UI thread: dispatch it against the
/// live host, then repaint exactly as a UI action would, and return the encoded
/// response line. Wrapped in `catch_unwind` so a dispatch panic still yields a
/// reply -- the transport reader must never deadlock waiting for one.
pub(super) fn control_dispatch_on_ui(window: &MainWindow, line: &str) -> String {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        super::LIVE.with(|cell| {
            let guard = cell.borrow();
            let Some(handles) = guard.as_ref() else {
                return protocol::session_error_json("live control handles are not installed");
            };
            // Live-only routes act on the renderer / play state the window owns;
            // everything else is a generic editor host dispatch that repaints via
            // `apply_refresh` so a human watching sees the agent's edit land live.
            match parse_live_route(line) {
                Some(LiveRoute::RenderFrame {
                    surface,
                    width,
                    height,
                }) => live_render_frame(window, handles, surface, width, height),
                Some(LiveRoute::GameViewPlay(action)) => {
                    live_game_view_play(window, handles, action)
                }
                Some(LiveRoute::GameViewSendText(text)) => live_game_view_send_text(handles, &text),
                Some(LiveRoute::GameViewSendInput(keys)) => match keys {
                    Ok(keys) => live_game_view_send_input(handles, &keys),
                    Err(err) => live_error_json(&err),
                },
                Some(LiveRoute::GameViewInputState) => live_game_view_input_state(handles),
                Some(LiveRoute::DockSelectPanel(panel)) => {
                    live_dock_select_panel(window, handles, &panel)
                }
                Some(LiveRoute::BuildScripts) => live_build_scripts(window, handles),
                Some(LiveRoute::ScriptReload) => live_reload_scripts(window, handles),
                Some(LiveRoute::SelectAsset { path }) => live_select_asset(window, handles, &path),
                Some(LiveRoute::ScrubTimeline { time }) => {
                    live_scrub_timeline(window, handles, time)
                }
                None => {
                    let outcome = {
                        let mut host = handles.host.borrow_mut();
                        protocol::dispatch_session_line(&mut host, line)
                    };
                    apply_refresh(window, &handles.host, &outcome.hints);
                    outcome.json
                }
            }
        })
    }))
    .unwrap_or_else(|_| protocol::session_error_json("live editor request panicked"))
}

/// Render a live editor view surface and return it as a base64 PNG. An explicit
/// width/height resizes that offscreen target for this capture; the next
/// render-timer tick restores the on-screen panel size.
fn live_render_frame(
    window: &MainWindow,
    handles: &LiveHandles,
    surface: LiveSurface,
    width: Option<u32>,
    height: Option<u32>,
) -> String {
    let captured = match surface {
        LiveSurface::Viewport => live_render_viewport_frame(window, handles, width, height),
        LiveSurface::GameView => live_render_game_view_frame(window, handles, width, height),
    };
    let (bytes, w, h) = match captured {
        Ok(captured) => captured,
        Err(err) => return live_error_json(&err),
    };
    match encode_png(&bytes, w, h) {
        Ok(png) => {
            let (non_blank, mean_luma) = summarize(&bytes);
            let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
            live_success_json(serde_json::json!({
                "width": w,
                "height": h,
                "nonBlank": non_blank,
                "meanLuma": mean_luma,
                "pngBase64": encoded,
            }))
        }
        Err(err) => live_error_json(&format!("render_frame encode failed: {err}")),
    }
}

fn live_render_viewport_frame(
    window: &MainWindow,
    handles: &LiveHandles,
    width: Option<u32>,
    height: Option<u32>,
) -> Result<(Vec<u8>, u32, u32), String> {
    let mut renderer = handles.renderer.borrow_mut();
    let original_size = (renderer.width(), renderer.height());
    let original_scale = renderer.scale_factor();
    let resized_for_capture = width.is_some() && height.is_some();
    if let (Some(w), Some(h)) = (width, height) {
        renderer.resize(w.clamp(1, 4096), h.clamp(1, 4096));
    }
    let scale = window.window().scale_factor();
    let (game_w_log, game_h_log) = game_view_size_from_surfaces(window);
    let game_surface = ViewportSurfaceMetrics::from_logical(game_w_log, game_h_log, scale);
    let fallback_surface = Some(ViewportSurfaceMetrics {
        device_width: renderer.width(),
        device_height: renderer.height(),
    });
    let bridge = window.global::<EditorBridge>();
    if let Some(metrics) = game_view_render_metrics_with_fallback(
        game_surface,
        fallback_surface,
        bridge.get_game_view_profile_index(),
        scale,
    ) {
        let (target_width, target_height) = metrics.size();
        renderer.set_screen_camera_preview_target(
            target_width,
            target_height,
            metrics.scale_factor,
        );
    } else {
        renderer.clear_screen_camera_preview_target();
    }
    let mut bytes = renderer.render();
    if let Some(frame) = renderer.wait_for_pending_readback(Duration::from_millis(25)) {
        bytes = frame;
    }
    let captured_size = (renderer.width(), renderer.height());
    if resized_for_capture {
        renderer.resize_display(original_size.0, original_size.1, original_scale);
    }
    Ok((bytes, captured_size.0, captured_size.1))
}

fn live_render_game_view_frame(
    window: &MainWindow,
    handles: &LiveHandles,
    width: Option<u32>,
    height: Option<u32>,
) -> Result<(Vec<u8>, u32, u32), String> {
    let mut renderer = handles.play_renderer.borrow_mut();
    let original_size = (renderer.width(), renderer.height());
    let original_scale = renderer.scale_factor();
    let resized_for_capture = width.is_some() && height.is_some();
    if let (Some(w), Some(h)) = (width, height) {
        renderer.resize(w.clamp(1, 4096), h.clamp(1, 4096));
    }
    if *handles.playing.borrow() {
        let maybe_live = {
            let mut backend = handles.play_backend.borrow_mut();
            if backend.is_active() {
                backend
                    .set_viewport_size(renderer.width(), renderer.height())
                    .map_err(|err| format!("game view resize failed: {err}"))?;
                let live = backend
                    .snapshot()
                    .map_err(|err| format!("game view snapshot failed: {err}"))?;
                let ui_canvases = backend
                    .ui_canvas_snapshots()
                    .map_err(|err| format!("game view UI snapshot failed: {err}"))?;
                Some((live, ui_canvases))
            } else {
                None
            }
        };
        if let Some((live, ui_canvases)) = maybe_live {
            renderer
                .apply_runtime_snapshot(&live, &ui_canvases)
                .map_err(|err| format!("game view snapshot apply failed: {err}"))?;
        } else {
            set_play_session_state(
                window,
                &handles.play_state,
                &handles.playing,
                &handles.paused,
                PlaySessionState::Stopped,
            );
        }
    } else {
        let world = handles
            .host
            .borrow()
            .service()
            .to_node_file()
            .map_err(|err| format!("game view serialize failed: {err}"))?;
        renderer
            .reload_runtime_world(&world)
            .map_err(|err| format!("game view reload failed: {err}"))?;
    }
    let mut bytes = renderer.render_runtime();
    if let Some(frame) = renderer.wait_for_pending_readback(Duration::from_millis(25)) {
        bytes = frame;
    }
    let captured_size = (renderer.width(), renderer.height());
    if resized_for_capture {
        renderer.resize_display(original_size.0, original_size.1, original_scale);
    }
    Ok((bytes, captured_size.0, captured_size.1))
}

/// Drive the visible Game View play path over the wire. `enter`/`stop` reuse the
/// same `enter_play`/`exit_play` the Play/Stop button uses; `pause`, `resume`,
/// and `step` drive the same state machine the toolbar uses. Runtime snapshots
/// are applied to both PlayMode views. Viewport remains an authoring surface
/// with its own editor camera; Game View remains exact runtime camera output.
fn live_game_view_play(window: &MainWindow, handles: &LiveHandles, action: PlayAction) -> String {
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
        let (world_w_log, world_h_log) = viewport_size_from_surfaces(window);
        let (play_w_log, play_h_log) = game_view_size_from_surfaces(window);
        let world_surface = ViewportSurfaceMetrics::from_logical(world_w_log, world_h_log, scale);
        let play_surface = ViewportSurfaceMetrics::from_logical(play_w_log, play_h_log, scale);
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

fn live_game_view_input_state(handles: &LiveHandles) -> String {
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

fn live_game_view_send_text(handles: &LiveHandles, text: &str) -> String {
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

fn live_game_view_send_input(handles: &LiveHandles, keys: &[String]) -> String {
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

fn live_dock_select_panel(window: &MainWindow, handles: &LiveHandles, panel: &str) -> String {
    if !crate::dock::registry::is_known(panel) {
        return live_error_json(&format!("unknown dock panel '{panel}'"));
    }
    let selected = {
        let mut dock = handles.dock.borrow_mut();
        let selected = dock.select_panel(panel);
        dock.push_models(window);
        selected
    };
    if selected {
        sync_viewport_context_from_dock(
            window,
            &handles.dock,
            &handles.host,
            &handles.viewport_frame_requests,
        );
        live_success_json(serde_json::json!({ "panel": panel }))
    } else {
        live_error_json(&format!("dock panel '{panel}' is not mounted"))
    }
}

fn live_build_scripts(window: &MainWindow, handles: &LiveHandles) -> String {
    let (result, job_id) = start_build_scripts_job(
        window,
        &handles.host,
        &handles.active_build,
        &handles.build_tx,
    );
    if result.status == EditorCommandStatus::Failed {
        return live_error_json(&result.message);
    }
    live_success_json(serde_json::json!({
        "jobId": job_id.map(EditorJobId::as_u64),
        "message": result.message,
    }))
}

fn live_reload_scripts(window: &MainWindow, handles: &LiveHandles) -> String {
    match reload_visible_play_scripts(
        window,
        &handles.host,
        &handles.play_backend,
        handles.project_root.as_path(),
    ) {
        Ok(result) => live_success_json(serde_json::json!({
            "mode": script_reload_mode_label(result.mode),
            "message": result.message,
        })),
        Err(message) => live_error_json(&format!("Script reload failed: {message}")),
    }
}

/// Select the asset at `path` (registry-relative) on the live host and repaint the
/// selection-driven surfaces, so a headless driver can populate the
/// selection-gated panels (Inspector, Timeline) without synthetic input. The
/// selection hints route through `apply_refresh` exactly as an asset-browser click
/// does, so the running window updates in place.
fn live_select_asset(window: &MainWindow, handles: &LiveHandles, path: &str) -> String {
    let outcome = {
        let mut host = handles.host.borrow_mut();
        let service = host.service_mut();
        let id = service
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == path)
            .map(|asset| asset.id);
        match id {
            Some(id) => Ok(service.select_asset(&id).refresh_hints),
            None => Err(format!("no asset at path: {path}")),
        }
    };
    match outcome {
        Ok(hints) => {
            apply_refresh(window, &handles.host, &hints);
            live_success_json(serde_json::json!({ "selected": path }))
        }
        Err(err) => live_error_json(&err),
    }
}

/// Preview the selected timeline at scrub time `time` in the live world viewport
/// and return the rendered frame as a base64 PNG -- the headless twin of dragging
/// the playhead. The sampled scene is loaded into the world renderer (so the
/// on-screen viewport also shows the previewed pose; the world view does not
/// reload the authoring scene over it in edit mode), rendered synchronously, and
/// encoded. Read-only: editor state is never mutated, so a later World-hinted
/// edit (which calls `reflect_world_to_viewport`) restores the authored scene; a
/// `SelectAsset` alone does not -- its refresh hints carry no `World`, so the
/// sampled pose persists on the on-screen world view until the next such edit
/// (irrelevant to this route's headless callers, which only consume the returned
/// PNG). Drive a `SelectAsset` for the timeline first so the sampler has a
/// selection.
///
/// The on-screen timeline panel's playhead is moved to `time` to match (the UI
/// scrub TouchArea sets `timeline-playhead-s` then calls `timeline-scrub`; this
/// headless twin mirrors both), so the panel and the previewed pose stay in sync
/// for anyone watching the window.
#[cfg(feature = "editor-package-acacia-timeline")]
fn live_scrub_timeline(window: &MainWindow, handles: &LiveHandles, time: f32) -> String {
    window
        .global::<EditorBridge>()
        .set_timeline_playhead_s(time);
    let scene = match handles.host.borrow().service().preview_timeline_scene(time) {
        Ok(scene) => scene,
        Err(err) => return live_error_json(&format!("scrub preview failed: {err}")),
    };
    let (bytes, w, h) = {
        let mut renderer = handles.renderer.borrow_mut();
        if let Err(err) = renderer.reload_world(&scene) {
            return live_error_json(&format!("scrub reload failed: {err}"));
        }
        REFLECT.with(|cell| {
            if let Some(reflect) = cell.borrow().as_ref() {
                *reflect.scrubbing.borrow_mut() = true;
            }
        });
        let mut bytes = renderer.render();
        if let Some(frame) = renderer.wait_for_pending_readback(Duration::from_millis(25)) {
            bytes = frame;
        }
        (bytes, renderer.width(), renderer.height())
    };
    // Keep the previewed pose on the on-screen world view for the next few ticks.
    request_viewport_frames(
        &handles.viewport_frame_requests,
        VIEWPORT_SETTLE_FRAME_REQUESTS,
    );
    match encode_png(&bytes, w, h) {
        Ok(png) => {
            let (non_blank, mean_luma) = summarize(&bytes);
            let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
            live_success_json(serde_json::json!({
                "time": time,
                "width": w,
                "height": h,
                "nonBlank": non_blank,
                "meanLuma": mean_luma,
                "pngBase64": encoded,
            }))
        }
        Err(err) => live_error_json(&format!("scrub encode failed: {err}")),
    }
}

#[cfg(not(feature = "editor-package-acacia-timeline"))]
fn live_scrub_timeline(_window: &MainWindow, _handles: &LiveHandles, _time: f32) -> String {
    live_error_json("Timeline scrub preview is unavailable: acacia-timeline is not enabled.")
}
