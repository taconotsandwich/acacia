use acacia_editor::service::{EditorCommandStatus, EditorJobId};

use crate::MainWindow;

use super::live_response::{live_error_json, live_success_json};
use super::script_build::{
    reload_visible_play_scripts, script_reload_mode_label, start_build_scripts_job,
};
use super::viewport_surfaces::sync_viewport_context_from_dock;
use super::{apply_refresh, LiveHandles};

pub(super) fn live_dock_select_panel(
    window: &MainWindow,
    handles: &LiveHandles,
    panel: &str,
) -> String {
    if !crate::dock::registry::is_known(panel) {
        return live_error_json(&format!("unknown dock panel '{panel}'"));
    }
    let selected = {
        let mut dock = handles.dock.borrow_mut();
        let selected = dock.open_or_select_panel(panel);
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
        live_error_json(&format!("dock panel '{panel}' is not available"))
    }
}

pub(super) fn live_build_scripts(window: &MainWindow, handles: &LiveHandles) -> String {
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

pub(super) fn live_reload_scripts(window: &MainWindow, handles: &LiveHandles) -> String {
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
pub(super) fn live_select_asset(window: &MainWindow, handles: &LiveHandles, path: &str) -> String {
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
