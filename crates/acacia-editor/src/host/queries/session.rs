//! Session-shaped queries (headless, application, build, diagnostics, jobs,
//! launcher, undo) answered from a published snapshot.

use std::collections::HashSet;
use std::path::PathBuf;

use acacia_editor_protocol::routes::{
    ApplicationRoute, BuildRoute, DiagnosticsRoute, HeadlessRoute, JobsRoute, LauncherRoute,
    RouteSpec, UndoRoute, closest_routes_hint, registry_fingerprint, route_spec, route_specs,
};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

use crate::host::{
    console_command_value, console_entry_value, console_level_rank, job_value,
    launcher_project_info_value, launcher_project_status_value, launcher_settings_value,
    nullable_string_response, object, object_bool_field, object_field, object_string_field,
    script_change_policy_label, script_reload_state_label, session_value, snapshot_value,
    string_arg,
};
use crate::state::{EditorPanelSnapshot, console_entries_with_diagnostics};

pub(in crate::host) fn answer_headless(
    snapshot: &EditorPanelSnapshot,
    route: HeadlessRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    Some(match route {
        HeadlessRoute::HeadlessSnapshot => snapshot_route(snapshot),
        HeadlessRoute::HeadlessDescribeRoute => describe_route(request),
        HeadlessRoute::HeadlessDescribeRoutes => describe_routes(),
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

pub(in crate::host) fn answer_build(
    snapshot: &EditorPanelSnapshot,
    route: BuildRoute,
) -> Option<EditorHostResponse> {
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
        DiagnosticsRoute::DiagnosticsEditorConsoleGetEntries => {
            Some(console_entries(snapshot, request))
        }
        DiagnosticsRoute::DiagnosticsEditorConsoleGetCommands => Some(console_commands()),
        _ => None,
    }
}

pub(in crate::host) fn answer_jobs(
    snapshot: &EditorPanelSnapshot,
    route: JobsRoute,
) -> Option<EditorHostResponse> {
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
        LauncherRoute::LauncherLauncherSettings => Some(launcher_settings()),
        LauncherRoute::LauncherLauncherRecentProjects => Some(recent_projects(snapshot)),
        LauncherRoute::LauncherLauncherValidateProjectPath => Some(validate_project_path(request)),
        _ => None,
    }
}

pub(in crate::host) fn answer_undo(
    snapshot: &EditorPanelSnapshot,
    route: UndoRoute,
) -> Option<EditorHostResponse> {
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

pub(in crate::host) fn describe_route(request: &EditorHostRequest) -> EditorHostResponse {
    let api = match string_arg(request, "api") {
        Ok(api) => api,
        Err(response) => return response,
    };
    match route_spec(&api) {
        Some(spec) => EditorHostResponse::success(Some((*spec).descriptor())),
        None => EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!(
                "The editor registry has no route spec for '{api}'.{}",
                closest_routes_hint(&api)
            ),
        ),
    }
}

pub(in crate::host) fn describe_routes() -> EditorHostResponse {
    let descriptors = route_specs()
        .copied()
        .map(RouteSpec::descriptor)
        .collect::<Vec<_>>();
    EditorHostResponse::success(Some(object([
        ("fingerprint", registry_fingerprint().into()),
        ("routes", EditorHostValue::List(descriptors)),
    ])))
}

pub(in crate::host) fn session_summary(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(session_value(
        snapshot,
        snapshot.play_session_state.editor_mode_name(),
    )))
}

pub(in crate::host) fn play_mode_state(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(
        snapshot
            .play_session_state
            .editor_mode_name()
            .to_string()
            .into(),
    ))
}

/// The launcher's recent-project list, as the session last published it.
pub(in crate::host) fn recent_projects(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(EditorHostValue::List(
        snapshot
            .recent_projects
            .iter()
            .cloned()
            .map(launcher_project_info_value)
            .collect(),
    )))
}

/// Validate a project path against the disk.
///
/// Nothing here reads editor state: the answer is a function of the requested
/// path and what is on disk under it, so the session and the snapshot path call
/// the same validation.
pub(in crate::host) fn validate_project_path(request: &EditorHostRequest) -> EditorHostResponse {
    let path = match string_arg(request, "path") {
        Ok(path) => path,
        Err(response) => return response,
    };
    let status = crate::recent::validate_project_path(&path);
    let (name, version) = acacia_project::manifest::ProjectManifest::load(&PathBuf::from(&path))
        .map(|manifest| (manifest.project.name, manifest.engine.version))
        .unwrap_or_else(|_| (String::new(), String::new()));
    EditorHostResponse::success(Some(launcher_project_status_value(status, name, version)))
}

pub(in crate::host) fn script_reload_state(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(object([
        (
            "state",
            script_reload_state_label(snapshot.script_reload_state).into(),
        ),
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

pub(in crate::host) fn launcher_settings() -> EditorHostResponse {
    EditorHostResponse::success(Some(launcher_settings_value()))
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
        console_command_value(
            "help",
            "Help",
            "List available editor console commands.",
            "help",
        ),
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
    let since = request
        .arguments
        .get("since")
        .and_then(EditorHostValue::as_u64);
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
        .filter(|(sequence, _)| {
            since.is_none_or(|since| sequence.is_some_and(|sequence| sequence > since))
        })
        .filter(|(_, entry)| {
            minimum_level.is_none_or(|minimum| {
                console_level_rank(entry.level.label()).unwrap_or(1) >= minimum
            })
        })
        .filter(|(_, entry)| {
            search.as_ref().is_none_or(|search| {
                entry.message.to_lowercase().contains(search)
                    || entry.source.to_lowercase().contains(search)
            })
        })
        .filter(|(_, entry)| {
            category
                .as_ref()
                .is_none_or(|category| &entry.source == category)
        })
        .filter(|(_, entry)| {
            !snapshot.console_collapse_enabled
                || include_collapsed
                || seen.insert((
                    entry.level.label(),
                    entry.source.clone(),
                    entry.message.clone(),
                ))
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
