#[cfg(feature = "editor-package-acacia-timeline")]
use base64::Engine as _;
#[cfg(feature = "editor-package-acacia-timeline")]
use std::time::Duration;

use acacia_editor::protocol;
use acacia_editor::service::{EditorCommandStatus, EditorJobId};
#[cfg(feature = "editor-package-acacia-timeline")]
use slint::ComponentHandle;

#[cfg(feature = "editor-package-acacia-timeline")]
use crate::EditorBridge;
use crate::MainWindow;

use super::live_capture::live_render_frame;
use super::live_game_view_control::{
    live_game_view_input_state, live_game_view_play, live_game_view_send_input,
    live_game_view_send_text,
};
#[cfg(feature = "editor-package-acacia-timeline")]
use super::live_response::encode_png;
use super::live_response::{live_error_json, live_success_json};
use super::live_route::{parse_live_route, LiveRoute};
use super::script_build::{
    reload_visible_play_scripts, script_reload_mode_label, start_build_scripts_job,
};
use super::viewport_surfaces::sync_viewport_context_from_dock;
use super::{apply_refresh, LiveHandles};
#[cfg(feature = "editor-package-acacia-timeline")]
use super::{request_viewport_frames, summarize, REFLECT, VIEWPORT_SETTLE_FRAME_REQUESTS};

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
