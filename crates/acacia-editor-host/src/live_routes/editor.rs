use crate::{
    background_work::BackgroundWorkCoordinator,
    builds::BuildRoles,
    live_response::{live_error_response, live_success_response},
};
use acacia_editor::{
    host::command_response,
    project::ScriptBuildReport,
    session::{EditorCommandResult, EditorRefreshHint, EditorSession},
};
use acacia_editor_protocol::{EditorHostResponse, EditorHostValue, routes::LightingBakeAction};
use acacia_scripting_core::ScriptReloadMode;

pub fn select_asset(session: &mut EditorSession, path: &str) -> EditorHostResponse {
    let asset_id = session
        .assets()
        .iter()
        .find(|asset| asset.path == path)
        .map(|asset| asset.id.clone());
    match asset_id {
        Some(asset_id) => command_response(
            session.select_asset(&asset_id),
            Some(EditorHostValue::from_json(serde_json::json!({ "selected": path }))),
        ),
        None => live_error_response(&format!("no asset at path: {path}")),
    }
}

pub fn build_scripts(session: &mut EditorSession, background: &BackgroundWorkCoordinator) -> super::RequestOutcome {
    let roles = BuildRoles::in_use(session);
    let start = background.start_script_build(session, roles, false);
    let mut outcome = super::RequestOutcome::began(start.result, start.job_id);
    if start.job_id.is_none() && outcome.response.is_success() {
        outcome.response.value = Some(EditorHostValue::from_json(serde_json::json!(
            ScriptBuildReport::nothing_to_build()
        )));
    }
    outcome
}

pub fn reload_scripts(session: &mut EditorSession) -> EditorHostResponse {
    let mut response = match crate::script_build::reload_play_scripts(session) {
        Ok(result) => live_success_response(serde_json::json!({
            "mode": match result.mode { ScriptReloadMode::Patch => "Patch", ScriptReloadMode::Full => "Full" },
            "message": result.message,
        })),
        Err(error) => live_error_response(&format!("Script reload failed: {error}")),
    };
    response.refresh_hints = ["Console", "Project", "Inspector"].map(str::to_owned).to_vec();
    response
}

pub fn select_dock_panel(dock: &mut acacia_editor::dock::controller::DockState, panel: &str) -> EditorHostResponse {
    if acacia_editor::panels::descriptor(panel).is_none() {
        return live_error_response(&format!("unknown dock panel '{panel}'"));
    }
    if dock.open_or_select_panel(panel) {
        live_success_response(serde_json::json!({ "panel": panel }))
    } else {
        live_error_response(&format!("dock panel '{panel}' is not available"))
    }
}

pub fn scrub_timeline(
    session: &mut EditorSession,
    render: &crate::render_coordinator::RenderCoordinator,
    action: acacia_editor_protocol::routes::TimelineScrubAction,
) -> EditorHostResponse {
    let ended = matches!(action, acacia_editor_protocol::routes::TimelineScrubAction::End);
    let update = render.scrub_timeline(session, action);
    let mut response = update.response;
    if let Some(preview) = acacia_editor::package::scene_preview(crate::render_coordinator::TIMELINE_PACKAGE) {
        if ended {
            (preview.stop)(session);
        }
        if let Some(time) = update.playhead {
            (preview.scrub)(session, time);
            response.refresh_hints.push("Inspector".to_owned());
        }
    }
    for error in update.restore_errors {
        session.push_console_entry(acacia_editor::state::ConsoleEntry::error(error, "editor"));
        if !response.refresh_hints.iter().any(|hint| hint == "Console") {
            response.refresh_hints.push("Console".to_owned());
        }
    }
    response
}

pub fn bake_lighting(
    services: &crate::editor_services::EditorServices,
    action: LightingBakeAction,
) -> super::RequestOutcome {
    if services.agentic_board.headless() && action == LightingBakeAction::Reflections {
        return live_error_response(
            "Reflection probes are captured from the frames the viewport draws, and a headless editor draws none",
        )
        .into();
    }
    let message = match &action {
        LightingBakeAction::Reflections => "Baking reflection probes.",
        LightingBakeAction::Scene { .. } => "Baking scene lighting.",
    };
    match services.start_lighting_bake(action) {
        Ok(job) => {
            let start = EditorCommandResult::succeeded(message, "lighting", vec![EditorRefreshHint::Jobs]);
            super::RequestOutcome::began(start, Some(job))
        }
        Err(error) => live_error_response(&error.to_string()).into(),
    }
}
