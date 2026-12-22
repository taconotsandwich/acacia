//! Session-shaped queries (headless, application, build, diagnostics, jobs,
//! launcher, undo) answered from a published snapshot.

use std::collections::HashSet;

use acacia_editor_protocol::routes::{
    ApplicationRoute, BuildRoute, DiagnosticsRoute, HeadlessRoute, JobsRoute, LauncherRoute, UndoRoute,
};
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue};

use crate::host::{
    console_command_value, console_entry_value, console_level_rank, job_value, nullable_string_response, object,
    object_bool_field, object_field, object_string_field, script_change_policy_label, script_reload_state_label,
    session_value, snapshot_value,
};
use crate::state::{EditorPanelSnapshot, console_entries_with_diagnostics};

pub(in crate::host) fn answer_headless(
    snapshot: &EditorPanelSnapshot,
    route: HeadlessRoute,
) -> Option<EditorHostResponse> {
    Some(match route {
        HeadlessRoute::HeadlessSnapshot => snapshot_route(snapshot),
    })
}

pub(in crate::host) fn answer_application(
    snapshot: &EditorPanelSnapshot,
    route: ApplicationRoute,
) -> Option<EditorHostResponse> {
    match route {
        ApplicationRoute::EditorApplicationSession => Some(session_summary(snapshot)),
        ApplicationRoute::EditorApplicationPlayModeState => Some(play_mode_state(snapshot)),
        _ => None,
    }
}

pub(in crate::host) fn answer_build(snapshot: &EditorPanelSnapshot, route: BuildRoute) -> Option<EditorHostResponse> {
    match route {
        BuildRoute::ScriptingScriptReloadState => Some(script_reload_state(snapshot)),
        _ => None,
    }
}

pub(in crate::host) fn answer_diagnostics(
    snapshot: &EditorPanelSnapshot,
    route: DiagnosticsRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match route {
        DiagnosticsRoute::DiagnosticsEditorConsoleGetEntries => Some(console_entries(snapshot, request)),
        DiagnosticsRoute::DiagnosticsEditorConsoleGetCommands => Some(console_commands()),
        _ => None,
    }
}

pub(in crate::host) fn answer_jobs(snapshot: &EditorPanelSnapshot, route: JobsRoute) -> Option<EditorHostResponse> {
    match route {
        JobsRoute::SessionJobsList => Some(session_jobs(snapshot)),
        _ => None,
    }
}

pub(in crate::host) fn answer_launcher(
    snapshot: &EditorPanelSnapshot,
    route: LauncherRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match route {
        LauncherRoute::LauncherLauncherSettings
        | LauncherRoute::LauncherLauncherRecentProjects
        | LauncherRoute::LauncherLauncherValidateProjectPath => Some(snapshot.launcher.dispatch(route, request)),
        _ => None,
    }
}

pub(in crate::host) fn answer_undo(snapshot: &EditorPanelSnapshot, route: UndoRoute) -> Option<EditorHostResponse> {
    Some(match route {
        UndoRoute::UndoEditorUndoCanUndo => can_undo(snapshot),
        UndoRoute::UndoEditorUndoCanRedo => can_redo(snapshot),
        UndoRoute::UndoEditorUndoNextUndoLabel => next_undo_label(snapshot),
        UndoRoute::UndoEditorUndoNextRedoLabel => next_redo_label(snapshot),
        _ => return None,
    })
}

pub(in crate::host) fn snapshot_route(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(snapshot_value(snapshot)))
}

pub(in crate::host) fn session_summary(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(session_value(
        snapshot,
        snapshot.play_session_state.editor_mode_name(),
    )))
}

pub(in crate::host) fn play_mode_state(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(snapshot.play_session_state.editor_mode_name().to_string().into()))
}

pub(in crate::host) fn script_reload_state(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(object([
        ("state", script_reload_state_label(snapshot.script_reload_state).into()),
        (
            "policy",
            script_change_policy_label(snapshot.script_change_policy).into(),
        ),
        ("locked", snapshot.script_reload_locked.into()),
    ])))
}

pub(in crate::host) fn session_jobs(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(EditorHostValue::List(
        snapshot.jobs.iter().cloned().map(job_value).collect(),
    )))
}

pub(in crate::host) fn can_undo(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(snapshot.can_undo.into()))
}

pub(in crate::host) fn can_redo(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(snapshot.can_redo.into()))
}

pub(in crate::host) fn next_undo_label(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    nullable_string_response(snapshot.undo_label.clone())
}

pub(in crate::host) fn next_redo_label(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    nullable_string_response(snapshot.redo_label.clone())
}

pub(in crate::host) fn console_commands() -> EditorHostResponse {
    EditorHostResponse::success(Some(EditorHostValue::List(vec![
        console_command_value("help", "Help", "List available editor console commands.", "help"),
        console_command_value("clear", "Clear", "Clear editor console entries.", "clear"),
    ])))
}

pub(in crate::host) fn console_entries(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let filter = request.arguments.get("filter").and_then(object_field);
    let minimum_level = filter
        .and_then(|fields| object_string_field(fields, "minimumLevel"))
        .and_then(|value| console_level_rank(&value));
    let search = filter
        .and_then(|fields| object_string_field(fields, "search"))
        .filter(|value| !value.is_empty())
        .map(|value| value.to_lowercase());
    let category = filter
        .and_then(|fields| object_string_field(fields, "category"))
        .filter(|value| !value.is_empty());
    let include_collapsed = filter
        .and_then(|fields| object_bool_field(fields, "includeCollapsed"))
        .unwrap_or(false);
    let since = request.arguments.get("since").and_then(EditorHostValue::as_u64);
    // Logged entries come first and carry their sequence numbers; the
    // diagnostics after them are current state rather than history, so they
    // have none and a reader asking for what is new does not get them again.
    let logged = snapshot.console_entries.len();
    let mut seen = HashSet::<(&'static str, String, String)>::new();
    let entries = console_entries_with_diagnostics(snapshot)
        .into_iter()
        .enumerate()
        .map(|(index, entry)| {
            let sequence = (index < logged).then(|| snapshot.console_first_sequence + index as u64);
            (sequence, entry)
        })
        .filter(|(sequence, _)| since.is_none_or(|since| sequence.is_some_and(|sequence| sequence > since)))
        .filter(|(_, entry)| {
            minimum_level.is_none_or(|minimum| console_level_rank(entry.level.label()).unwrap_or(1) >= minimum)
        })
        .filter(|(_, entry)| {
            search.as_ref().is_none_or(|search| {
                entry.message.to_lowercase().contains(search) || entry.source.to_lowercase().contains(search)
            })
        })
        .filter(|(_, entry)| category.as_ref().is_none_or(|category| &entry.source == category))
        .filter(|(_, entry)| {
            !snapshot.console_collapse_enabled
                || include_collapsed
                || seen.insert((entry.level.label(), entry.source.clone(), entry.message.clone()))
        })
        .map(|(sequence, entry)| {
            let mut value = console_entry_value(entry);
            if let EditorHostValue::Object(fields) = &mut value {
                fields.insert(
                    "sequence".to_owned(),
                    sequence.map_or(EditorHostValue::Null, EditorHostValue::U64),
                );
            }
            value
        })
        .collect();
    EditorHostResponse::success(Some(EditorHostValue::List(entries)))
}
