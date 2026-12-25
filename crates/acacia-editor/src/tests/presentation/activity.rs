use super::*;
use crate::session::RunJobSnapshot;

#[test]
fn task_status_label_maps_every_job_status() {
    assert_eq!(task_status_label(&EditorJobStatus::Queued), "queued");
    assert_eq!(task_status_label(&EditorJobStatus::Running), "running");
    assert_eq!(task_status_label(&EditorJobStatus::Succeeded), "done");
    assert_eq!(task_status_label(&EditorJobStatus::Failed), "failed");
    assert_eq!(task_status_label(&EditorJobStatus::Cancelled), "cancelled");
}

fn run_job(id: &str, label: &str, status: EditorJobStatus, progress_percent: u8, message: &str) -> RunJobSnapshot {
    RunJobSnapshot {
        id: id.into(),
        label: label.into(),
        status,
        progress_percent,
        message: message.into(),
        queued_at_ms: 1,
        started_at_ms: Some(2),
        duration_ms: None,
    }
}

#[test]
fn task_rows_map_run_jobs_with_status_and_progress() {
    use crate::session::{EditorJobKind, EditorSession};

    let mut session = EditorSession::new();
    session.enqueue_job(EditorJobKind::BuildScripts, "The work behind the first run");
    session.add_run_job(run_job(
        "session:1",
        "Build Scripts",
        EditorJobStatus::Running,
        40,
        "Compiling.",
    ));
    session.add_run_job(run_job(
        "session:2",
        "Import",
        EditorJobStatus::Failed,
        10,
        "Import failed.",
    ));

    let snapshot = session.snapshot();
    let rows = task_rows(&snapshot);
    assert_eq!(rows.len(), 2);

    let build = &rows[0];
    assert_eq!(build.id, "session:1");
    assert_eq!(build.label.as_str(), "Build Scripts");
    assert_eq!(build.status.as_str(), "running");
    assert_eq!(build.progress, 40);
    assert_eq!(build.message.as_str(), "Compiling.");
    assert!(build.is_running);
    assert!(!build.is_failed);

    let import = &rows[1];
    assert_eq!(import.id, "session:2");
    assert_eq!(import.status.as_str(), "failed");
    assert!(!import.is_running);
    assert!(import.is_failed);
    assert_eq!(import.message.as_str(), "Import failed. See Log.");
}

#[test]
fn task_rows_empty_for_snapshot_without_jobs() {
    let state = crate::state::EditorState::default();
    let snapshot = state.snapshot();
    assert!(task_rows(&snapshot).is_empty());
}

#[test]
fn log_rows_filter_collapse_and_keep_detail() {
    let mut snapshot = crate::state::EditorState::default().snapshot();
    snapshot.console_entries = vec![
        ConsoleEntry::info("Editor ready", "editor"),
        ConsoleEntry::warn("Missing normal map", "import"),
        ConsoleEntry::error("Script build failed\nstderr: CS0103", "scripting"),
        ConsoleEntry::error("Script build failed\nstderr: CS0103", "scripting"),
    ]
    .into();
    let visible = visible_log_entries(
        &snapshot,
        LogOptions {
            show_info: false,
            show_warn: true,
            show_error: true,
            collapse_duplicates: true,
        },
        None,
    );
    assert_eq!(visible.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![1, 2]);

    let row = log_row(2, &visible[1].1, true, false);
    assert_eq!(row.index, 2);
    assert_eq!(row.level.as_str(), "Error");
    assert_eq!(row.summary.as_str(), "Script build failed");
    assert_eq!(row.detail.as_str(), "Script build failed\nstderr: CS0103");
    assert!(row.selected);
}

#[test]
fn log_rows_include_derived_validation_diagnostics() {
    let mut state = crate::state::EditorState::default();
    state.set_component_manifest(acacia_api_manifest::DescriptorManifest::new());
    state.report_info("Editor ready", "editor");
    let mut node = node("player", "Player", None, 0);
    node.components.insert(
        "SpriteRenderer".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_nodes(vec![node]);
    let snapshot = state.snapshot();

    let visible = visible_log_entries(
        &snapshot,
        LogOptions {
            show_info: false,
            show_warn: true,
            show_error: true,
            collapse_duplicates: false,
        },
        None,
    );

    assert_eq!(visible.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![1]);
    let row = log_row(visible[0].0, &visible[0].1, true, false);
    assert_eq!(row.index, 1);
    assert_eq!(row.level.as_str(), "Warn");
    assert_eq!(row.source.as_str(), "validation");
    assert!(row.detail.as_str().contains("SpriteRenderer"));
}

#[test]
fn debugger_rows_include_reload_state_policy_and_runtime_errors() {
    let mut snapshot = crate::state::EditorState::default().snapshot();
    snapshot.script_reload_state = ScriptReloadState::ReloadFailed;
    snapshot.script_change_policy = ScriptChangePolicy::StopPlayAndReload;
    snapshot.console_entries = vec![
        ConsoleEntry::error("play step failed\nstack: Update", "play"),
        ConsoleEntry::error("asset import failed", "import"),
    ]
    .into();

    let rows = debugger_rows(&snapshot);
    assert_eq!(rows[0].section.as_str(), "Scripts");
    assert_eq!(rows[0].label.as_str(), "Reload state");
    assert_eq!(rows[0].value.as_str(), "Reload failed");
    assert_eq!(rows[0].severity.as_str(), "Error");
    assert_eq!(rows[1].value.as_str(), "Stop play and reload");
    assert!(rows.iter().any(|row| {
        row.section.as_str() == "Errors" && row.label.as_str() == "play" && row.value.as_str() == "play step failed"
    }));
    assert!(!rows.iter().any(|row| row.label.as_str() == "import"));
}

#[test]
fn published_log_selection_survives_new_entries_and_resolves_filtered_rows() {
    let mut session = crate::session::EditorSession::new();
    session.push_console_entry(ConsoleEntry::info("First", "test"));
    session.push_console_entry(ConsoleEntry::warn("Second", "test"));
    let first = session.snapshot().log_panel;
    assert_eq!(first.selected.as_ref().unwrap().summary, "Second");
    session.push_console_entry(ConsoleEntry::error("Third", "test"));
    assert_eq!(
        session.snapshot().log_panel.selected.as_ref().unwrap().summary,
        "Second"
    );
    session.log_view_mut().set_options(LogOptions {
        show_info: false,
        show_warn: false,
        show_error: true,
        collapse_duplicates: true,
    });
    let filtered = session.snapshot_handle().read().snapshot;
    assert_eq!(filtered.log_panel.rows.len(), 1);
    assert_eq!(filtered.log_panel.selected.as_ref().unwrap().summary, "Third");
    assert_eq!(first.selected.as_ref().unwrap().summary, "Second");
    session.clear_console();
    assert!(session.snapshot().log_panel.selected.is_none());
}

#[test]
fn problem_counts_ignore_the_log_level_filters() {
    let mut session = crate::session::EditorSession::new();
    session.push_console_entry(ConsoleEntry::info("First", "test"));
    session.push_console_entry(ConsoleEntry::warn("Second", "test"));
    session.push_console_entry(ConsoleEntry::warn("Second", "test"));
    session.push_console_entry(ConsoleEntry::error("Third", "test"));
    session.log_view_mut().set_options(LogOptions {
        show_info: false,
        show_warn: false,
        show_error: false,
        collapse_duplicates: true,
    });
    let snapshot = session.snapshot_handle().read().snapshot;
    assert_eq!(log_problem_counts(&snapshot), (2, 1));
}
