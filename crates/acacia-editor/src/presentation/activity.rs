mod input_debugger;
mod log_view;
pub use input_debugger::{input_debugger_rows, input_debugger_status, input_trace_rows};
pub use log_view::{LogGame, LogGames, LogPanel, LogView};

use std::collections::HashSet;

use crate::session::{EditorJobStatus, RunJobSnapshot, ScriptChangePolicy, ScriptReloadState};
use crate::state::{ConsoleEntry, ConsoleLevel, EditorPanelSnapshot, console_entries_with_diagnostics};
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogRow {
    pub index: i32,
    pub level: String,
    pub summary: String,
    pub detail: String,
    pub source: String,
    /// The game that wrote the entry. Empty for the editor's own entries, and
    /// while the Console does not tell the games apart.
    pub game: String,
    pub selected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskRow {
    /// The run job's id, which `observe` and the route that cancels a job take
    /// too.
    pub id: String,
    pub label: String,
    pub status: String,
    pub progress: i32,
    pub message: String,
    pub is_running: bool,
    pub is_failed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DebuggerRow {
    pub section: String,
    pub label: String,
    pub value: String,
    pub detail: String,
    pub severity: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogOptions {
    pub show_info: bool,
    pub show_warn: bool,
    pub show_error: bool,
    pub collapse_duplicates: bool,
}

/// The entries `options` show, by their place in the Console. `game` names
/// whose entries those are once the Console tells the games apart; an entry
/// then repeats only what the same game wrote.
pub fn visible_log_entries(
    snapshot: &EditorPanelSnapshot,
    options: LogOptions,
    game: Option<&LogGame>,
) -> Vec<(usize, ConsoleEntry)> {
    let mut rows = Vec::new();
    let mut seen = HashSet::<(&'static str, String, String, Option<String>)>::new();
    for (index, entry) in console_entries_with_diagnostics(snapshot).into_iter().enumerate() {
        if !log_level_visible(&entry.level, options) || game.is_some_and(|game| !game.shows(&entry)) {
            continue;
        }
        let signature = (
            log_level_label(&entry.level),
            entry.source.clone(),
            entry.message.clone(),
            entry.instance.clone().filter(|_| game.is_some()),
        );
        if options.collapse_duplicates && !seen.insert(signature) {
            continue;
        }
        rows.push((index, entry));
    }
    rows
}

/// How many warnings and errors the console and diagnostics hold, counted
/// without the log panel's level filters.
pub fn log_problem_counts(snapshot: &EditorPanelSnapshot) -> (usize, usize) {
    console_entries_with_diagnostics(snapshot)
        .iter()
        .fold((0, 0), |(warnings, errors), entry| match entry.level {
            ConsoleLevel::Info => (warnings, errors),
            ConsoleLevel::Warn => (warnings + 1, errors),
            ConsoleLevel::Error => (warnings, errors + 1),
        })
}

fn log_level_visible(level: &ConsoleLevel, options: LogOptions) -> bool {
    match level {
        ConsoleLevel::Info => options.show_info,
        ConsoleLevel::Warn => options.show_warn,
        ConsoleLevel::Error => options.show_error,
    }
}

/// Map the snapshot's run jobs into the Tasks panel rows. Pure so it can be
/// unit tested without a window; `set_tasks` just pushes the result onto the
/// Tasks contract.
pub fn task_rows(snapshot: &EditorPanelSnapshot) -> Vec<TaskRow> {
    snapshot.run_jobs.iter().map(task_row).collect()
}

fn task_row(job: &RunJobSnapshot) -> TaskRow {
    let status = task_status_label(&job.status);
    TaskRow {
        id: job.id.clone(),
        label: String::from(job.label.as_str()),
        status: String::from(status),
        progress: i32::from(job.progress_percent),
        message: String::from(task_message(job).as_str()),
        is_running: job.status == EditorJobStatus::Running,
        is_failed: job.status == EditorJobStatus::Failed,
    }
}

fn task_message(job: &RunJobSnapshot) -> String {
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

/// The row of `entry`, which names its game when the Console tells the games
/// apart.
pub fn log_row(index: usize, entry: &ConsoleEntry, selected: bool, names_games: bool) -> LogRow {
    LogRow {
        index: index as i32,
        level: String::from(log_level_label(&entry.level)),
        summary: String::from(log_summary(&entry.message).as_str()),
        detail: String::from(entry.message.as_str()),
        source: String::from(entry.source.as_str()),
        game: entry.instance.clone().filter(|_| names_games).unwrap_or_default(),
        selected,
    }
}

pub fn log_summary(message: &str) -> String {
    message
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
        .to_string()
}

pub fn debugger_rows(snapshot: &EditorPanelSnapshot) -> Vec<DebuggerRow> {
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

fn debugger_row(section: &str, label: &str, value: &str, detail: &str, severity: &str) -> DebuggerRow {
    DebuggerRow {
        section: String::from(section),
        label: String::from(label),
        value: String::from(value),
        detail: String::from(detail),
        severity: String::from(severity),
    }
}

fn debugger_source(source: &str) -> bool {
    matches!(source, "play" | "runtime" | "scripting" | "script-reload" | "viewport")
}

/// Short display strings for log levels. The Slint side matches on these exact
/// words ("Error"/"Warn") to pick row colors.
pub fn log_level_label(level: &ConsoleLevel) -> &'static str {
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
        ScriptChangePolicy::ReloadAndContinue => "Apply supported script changes while play mode is active.",
        ScriptChangePolicy::ReloadAfterPlay => "Queue script reload until the play session exits.",
        ScriptChangePolicy::StopPlayAndReload => "Stop the active play session before applying script changes.",
    }
}

/// Lowercase status words for Tasks-panel rows. The Slint side compares against
/// these exact strings ("running"/"failed"/...) to pick the row's status-dot
/// color; `TaskRow` also carries precomputed `is-running`/`is-failed` booleans.
pub fn task_status_label(status: &EditorJobStatus) -> &'static str {
    match status {
        EditorJobStatus::Queued => "queued",
        EditorJobStatus::Running => "running",
        EditorJobStatus::Succeeded => "done",
        EditorJobStatus::Failed => "failed",
        EditorJobStatus::Cancelled => "cancelled",
    }
}

pub fn selected_log_index(visible: &[(usize, ConsoleEntry)], requested: i32) -> i32 {
    if visible.iter().any(|(index, _)| *index as i32 == requested) {
        requested
    } else {
        visible.last().map(|(index, _)| *index as i32).unwrap_or(-1)
    }
}
