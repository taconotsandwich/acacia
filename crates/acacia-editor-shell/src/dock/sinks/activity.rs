use std::collections::HashSet;

use acacia_editor::session::{
    EditorJobSnapshot, EditorJobStatus, ScriptChangePolicy, ScriptReloadState,
};
use acacia_editor::state::{
    console_entries_with_diagnostics, ConsoleEntry, ConsoleLevel, EditorPanelSnapshot,
};
use slint::SharedString;

use super::{vec_model, EditorBridge, PanelSurfaces};
use crate::{DebuggerRow, LogRow, TaskRow};

#[derive(Clone, Copy)]
pub(super) struct LogOptions {
    pub(super) show_info: bool,
    pub(super) show_warn: bool,
    pub(super) show_error: bool,
    pub(super) collapse_duplicates: bool,
}

impl LogOptions {
    fn from_bridge(bridge: &EditorBridge) -> Self {
        Self {
            show_info: bridge.get_log_show_info(),
            show_warn: bridge.get_log_show_warn(),
            show_error: bridge.get_log_show_error(),
            collapse_duplicates: bridge.get_log_collapse_duplicates(),
        }
    }
}

pub(super) fn set_log(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let bridge = surfaces.bridge();
    let options = LogOptions::from_bridge(bridge);
    let visible = visible_log_entries(snapshot, options);
    let requested = bridge.get_selected_log_index();
    let selected_index = if visible.iter().any(|(index, _)| *index as i32 == requested) {
        requested
    } else {
        visible.last().map(|(index, _)| *index as i32).unwrap_or(-1)
    };
    bridge.set_selected_log_index(selected_index);

    let rows = visible
        .iter()
        .map(|(index, entry)| log_row(*index, entry, *index as i32 == selected_index))
        .collect::<Vec<_>>();
    bridge.set_log_rows(vec_model(rows));

    if selected_index >= 0 {
        if let Some((_, entry)) = visible
            .iter()
            .find(|(index, _)| *index as i32 == selected_index)
        {
            bridge.set_selected_log_level(SharedString::from(log_level_label(&entry.level)));
            bridge.set_selected_log_summary(SharedString::from(log_summary(&entry.message)));
            bridge.set_selected_log_detail(SharedString::from(entry.message.as_str()));
            bridge.set_selected_log_source(SharedString::from(entry.source.as_str()));
            return;
        }
    }
    bridge.set_selected_log_level(SharedString::new());
    bridge.set_selected_log_summary(SharedString::new());
    bridge.set_selected_log_detail(SharedString::new());
    bridge.set_selected_log_source(SharedString::new());
}

pub(super) fn visible_log_entries(
    snapshot: &EditorPanelSnapshot,
    options: LogOptions,
) -> Vec<(usize, ConsoleEntry)> {
    let mut rows = Vec::new();
    let mut seen = HashSet::<(&'static str, String, String)>::new();
    for (index, entry) in console_entries_with_diagnostics(snapshot)
        .into_iter()
        .enumerate()
    {
        if !log_level_visible(&entry.level, options) {
            continue;
        }
        let signature = (
            log_level_label(&entry.level),
            entry.source.clone(),
            entry.message.clone(),
        );
        if options.collapse_duplicates && !seen.insert(signature) {
            continue;
        }
        rows.push((index, entry));
    }
    rows
}

fn log_level_visible(level: &ConsoleLevel, options: LogOptions) -> bool {
    match level {
        ConsoleLevel::Info => options.show_info,
        ConsoleLevel::Warn => options.show_warn,
        ConsoleLevel::Error => options.show_error,
    }
}

pub(super) fn set_debugger(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let bridge = surfaces.bridge();
    bridge.set_debugger_rows(vec_model(debugger_rows(snapshot)));
}

pub(super) fn set_tasks(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let bridge = surfaces.bridge();
    bridge.set_task_rows(vec_model(task_rows(snapshot)));
}

/// Map the snapshot's job queue into the Tasks panel rows. Pure so it can be
/// unit tested without a window; `set_tasks` just pushes the result onto the
/// bridge.
pub(super) fn task_rows(snapshot: &EditorPanelSnapshot) -> Vec<TaskRow> {
    snapshot.jobs.iter().map(task_row).collect()
}

fn task_row(job: &EditorJobSnapshot) -> TaskRow {
    let status = task_status_label(&job.status);
    TaskRow {
        id: job.id.as_u64() as i32,
        label: SharedString::from(job.label.as_str()),
        status: SharedString::from(status),
        progress: i32::from(job.progress_percent),
        message: SharedString::from(task_message(job).as_str()),
        is_running: job.status == EditorJobStatus::Running,
        is_failed: job.status == EditorJobStatus::Failed,
    }
}

fn task_message(job: &EditorJobSnapshot) -> String {
    match job.status {
        EditorJobStatus::Failed => {
            let summary = job.message.trim();
            if summary.is_empty() {
                "Failed - see Log".to_string()
            } else {
                format!("{summary} See Log.")
            }
        }
        EditorJobStatus::Cancelled => "Cancelled".to_string(),
        _ => job.message.clone(),
    }
}

pub(super) fn log_row(index: usize, entry: &ConsoleEntry, selected: bool) -> LogRow {
    LogRow {
        index: index as i32,
        level: SharedString::from(log_level_label(&entry.level)),
        summary: SharedString::from(log_summary(&entry.message).as_str()),
        detail: SharedString::from(entry.message.as_str()),
        source: SharedString::from(entry.source.as_str()),
        selected,
    }
}

fn log_summary(message: &str) -> String {
    message
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
        .to_string()
}

pub(super) fn debugger_rows(snapshot: &EditorPanelSnapshot) -> Vec<DebuggerRow> {
    let mut rows = vec![
        debugger_row(
            "Scripts",
            "Reload state",
            script_reload_state_label(snapshot.script_reload_state),
            script_reload_state_detail(snapshot.script_reload_state),
            if snapshot.script_reload_state == ScriptReloadState::ReloadFailed {
                "Error"
            } else if snapshot.script_reload_state == ScriptReloadState::ReloadPending {
                "Warn"
            } else {
                "Info"
            },
        ),
        debugger_row(
            "Scripts",
            "Change policy",
            script_change_policy_label(snapshot.script_change_policy),
            script_change_policy_detail(snapshot.script_change_policy),
            "Info",
        ),
    ];

    for entry in snapshot
        .console_entries
        .iter()
        .rev()
        .filter(|entry| entry.level == ConsoleLevel::Error && debugger_source(&entry.source))
        .take(6)
    {
        rows.push(debugger_row(
            "Errors",
            entry.source.as_str(),
            log_summary(&entry.message).as_str(),
            entry.message.as_str(),
            "Error",
        ));
    }

    rows
}

fn debugger_row(
    section: &str,
    label: &str,
    value: &str,
    detail: &str,
    severity: &str,
) -> DebuggerRow {
    DebuggerRow {
        section: SharedString::from(section),
        label: SharedString::from(label),
        value: SharedString::from(value),
        detail: SharedString::from(detail),
        severity: SharedString::from(severity),
    }
}

fn debugger_source(source: &str) -> bool {
    matches!(
        source,
        "play" | "runtime" | "scripting" | "script-reload" | "viewport"
    )
}

/// Short display strings for log levels. The Slint side matches on these exact
/// words ("Error"/"Warn") to pick row colors.
fn log_level_label(level: &ConsoleLevel) -> &'static str {
    match level {
        ConsoleLevel::Info => "Info",
        ConsoleLevel::Warn => "Warn",
        ConsoleLevel::Error => "Error",
    }
}

fn script_reload_state_label(state: ScriptReloadState) -> &'static str {
    match state {
        ScriptReloadState::Idle => "Idle",
        ScriptReloadState::Building => "Building",
        ScriptReloadState::ReloadPending => "Reload pending",
        ScriptReloadState::Reloading => "Reloading",
        ScriptReloadState::ReloadFailed => "Reload failed",
    }
}

fn script_reload_state_detail(state: ScriptReloadState) -> &'static str {
    match state {
        ScriptReloadState::Idle => "No script build or reload is active.",
        ScriptReloadState::Building => "Build Scripts is compiling managed assemblies.",
        ScriptReloadState::ReloadPending => "Reload is waiting for the active lock or policy.",
        ScriptReloadState::Reloading => "The play session is applying script changes.",
        ScriptReloadState::ReloadFailed => {
            "The last build or reload failed. Select the Log entry for full diagnostics."
        }
    }
}

fn script_change_policy_label(policy: ScriptChangePolicy) -> &'static str {
    match policy {
        ScriptChangePolicy::ReloadAndContinue => "Reload and continue",
        ScriptChangePolicy::ReloadAfterPlay => "Reload after play",
        ScriptChangePolicy::StopPlayAndReload => "Stop play and reload",
    }
}

fn script_change_policy_detail(policy: ScriptChangePolicy) -> &'static str {
    match policy {
        ScriptChangePolicy::ReloadAndContinue => {
            "Apply supported script changes while play mode is active."
        }
        ScriptChangePolicy::ReloadAfterPlay => "Queue script reload until the play session exits.",
        ScriptChangePolicy::StopPlayAndReload => {
            "Stop the active play session before applying script changes."
        }
    }
}

/// Lowercase status words for Tasks-panel rows. The Slint side compares against
/// these exact strings ("running"/"failed"/...) to pick the row's status-dot
/// color; `TaskRow` also carries precomputed `is-running`/`is-failed` booleans.
pub(super) fn task_status_label(status: &EditorJobStatus) -> &'static str {
    match status {
        EditorJobStatus::Queued => "queued",
        EditorJobStatus::Running => "running",
        EditorJobStatus::Succeeded => "done",
        EditorJobStatus::Failed => "failed",
        EditorJobStatus::Cancelled => "cancelled",
    }
}
