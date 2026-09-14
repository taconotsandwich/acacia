use acacia_editor::session::{EditorCommandStatus, EditorJobId};
use acacia_editor_protocol::{routes::build_scripts_result_value, EditorHostResponse};

use crate::MainWindow;

use super::action_context::ActionContext;
use super::apply_refresh;
use super::script_build::{reload_visible_play_scripts, script_reload_mode_label};
use super::viewport_context::sync_viewport_context_from_dock;
use acacia_editor_host::live_response::{live_error_response, live_success_response};

pub(super) fn live_dock_select_panel(
    window: &MainWindow,
    actions: &ActionContext,
    panel: &str,
) -> EditorHostResponse {
    if acacia_editor::panels::descriptor(panel).is_none() {
        return live_error_response(&format!("unknown dock panel '{panel}'"));
    }
    let selected = {
        let mut dock = actions.dock().borrow_mut();
        let selected = dock.open_or_select_panel(panel);
        crate::dock::bind::push_models(&mut dock, window);
        selected
    };
    if selected {
        sync_viewport_context_from_dock(
            window,
            actions.dock(),
            actions.session(),
            actions.render(),
            actions.ui().floating_windows(),
        );
        live_success_response(serde_json::json!({ "panel": panel }))
    } else {
        live_error_response(&format!("dock panel '{panel}' is not available"))
    }
}

pub(super) fn live_build_scripts(
    window: &MainWindow,
    actions: &ActionContext,
) -> EditorHostResponse {
    let start = actions
        .background()
        .start_script_build(window, actions.session(), actions.ui());
    if start.result.status == EditorCommandStatus::Failed {
        return live_error_response(&start.result.message);
    }
    EditorHostResponse::success(Some(build_scripts_result_value(
        start.job_id.map(EditorJobId::as_u64),
        start.result.message,
    )))
}

pub(super) fn live_reload_scripts(
    window: &MainWindow,
    actions: &ActionContext,
) -> EditorHostResponse {
    match reload_visible_play_scripts(
        window,
        actions.session(),
        actions.ui().floating_windows(),
        actions.ui().thumbnails(),
    ) {
        Ok(result) => live_success_response(serde_json::json!({
            "mode": script_reload_mode_label(result.mode),
            "message": result.message,
        })),
        Err(message) => live_error_response(&format!("Script reload failed: {message}")),
    }
}

/// Select the asset at `path` (registry-relative) on the live host and repaint the
/// selection-driven surfaces, so a headless driver can populate the
/// selection-gated panels (Inspector, Timeline) without synthetic input. The
/// selection hints route through `apply_refresh` exactly as an asset-browser click
/// does, so the running window updates in place.
pub(super) fn live_select_asset(
    window: &MainWindow,
    actions: &ActionContext,
    path: &str,
) -> EditorHostResponse {
    let outcome = {
        let mut session = actions.session().borrow_mut();
        let id = session
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == path)
            .map(|asset| asset.id);
        match id {
            Some(id) => Ok(session.select_asset(&id).refresh_hints),
            None => Err(format!("no asset at path: {path}")),
        }
    };
    match outcome {
        Ok(hints) => {
            apply_refresh(window, actions, &hints);
            live_success_response(serde_json::json!({ "selected": path }))
        }
        Err(err) => live_error_response(&err),
    }
}
