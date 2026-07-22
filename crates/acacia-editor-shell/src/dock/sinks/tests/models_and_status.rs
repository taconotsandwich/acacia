use super::*;

fn inspector_row_named(name: &str) -> InspectorRow {
    InspectorRow {
        name: SharedString::from(name),
        array_index: -1,
        ..Default::default()
    }
}

#[test]
fn replace_model_rows_same_length_keeps_handle_and_updates_data() {
    // The persistent inspector model the bridge holds: a same-length refresh
    // (the common case after a field commit) must update rows in place
    // without swapping the model, so ListView delegates and the focused
    // field survive.
    let model = Rc::new(VecModel::from(vec![
        inspector_row_named("alpha"),
        inspector_row_named("beta"),
    ]));
    let before = Rc::as_ptr(&model);

    replace_model_rows(
        &model,
        vec![
            inspector_row_named("alpha-2"),
            inspector_row_named("beta-2"),
        ],
    );

    assert_eq!(Rc::as_ptr(&model), before, "model handle must be preserved");
    assert_eq!(model.row_count(), 2);
    assert_eq!(model.row_data(0).unwrap().name.as_str(), "alpha-2");
    assert_eq!(model.row_data(1).unwrap().name.as_str(), "beta-2");
}

#[test]
fn replace_model_rows_different_length_replaces_contents() {
    // A length change (selection change, fold toggle, add/remove component)
    // rebuilds the contents wholesale; dropping focus there is expected.
    let model = Rc::new(VecModel::from(vec![inspector_row_named("only")]));
    let before = Rc::as_ptr(&model);

    replace_model_rows(
        &model,
        vec![
            inspector_row_named("first"),
            inspector_row_named("second"),
            inspector_row_named("third"),
        ],
    );

    assert_eq!(Rc::as_ptr(&model), before, "model handle must be preserved");
    assert_eq!(model.row_count(), 3);
    assert_eq!(model.row_data(0).unwrap().name.as_str(), "first");
    assert_eq!(model.row_data(2).unwrap().name.as_str(), "third");
}

#[test]
fn task_status_label_maps_every_job_status() {
    assert_eq!(task_status_label(&EditorJobStatus::Queued), "queued");
    assert_eq!(task_status_label(&EditorJobStatus::Running), "running");
    assert_eq!(task_status_label(&EditorJobStatus::Succeeded), "done");
    assert_eq!(task_status_label(&EditorJobStatus::Failed), "failed");
    assert_eq!(task_status_label(&EditorJobStatus::Cancelled), "cancelled");
}

#[test]
fn task_rows_map_snapshot_jobs_with_status_and_progress() {
    use acacia_editor::session::{EditorCommandErrorKind, EditorJobKind, EditorSession};

    let mut session = EditorSession::new();
    let running = session.enqueue_job(EditorJobKind::BuildScripts, "Build Scripts");
    session.start_job(running);
    session.update_job_progress(running, 40, "Compiling.");
    let failed = session.enqueue_job(EditorJobKind::ImportAssets, "Import");
    session.start_job(failed);
    session.fail_job(
        failed,
        EditorCommandErrorKind::ExternalTool,
        "Import failed.",
    );

    let snapshot = session.snapshot();
    let rows = task_rows(&snapshot);
    assert_eq!(rows.len(), 2);

    let build = &rows[0];
    assert_eq!(build.id, running.as_u64() as i32);
    assert_eq!(build.label.as_str(), "Build Scripts");
    assert_eq!(build.status.as_str(), "running");
    assert_eq!(build.progress, 40);
    assert_eq!(build.message.as_str(), "Compiling.");
    assert!(build.is_running);
    assert!(!build.is_failed);

    let import = &rows[1];
    assert_eq!(import.status.as_str(), "failed");
    assert!(!import.is_running);
    assert!(import.is_failed);
    assert_eq!(import.message.as_str(), "Import failed. See Log.");
}

#[test]
fn task_rows_empty_for_snapshot_without_jobs() {
    let state = acacia_editor::state::EditorState::default();
    let snapshot = state.snapshot();
    assert!(task_rows(&snapshot).is_empty());
}

#[test]
fn log_rows_filter_collapse_and_keep_detail() {
    let mut snapshot = acacia_editor::state::EditorState::default().snapshot();
    snapshot.console_entries = vec![
        ConsoleEntry::info("Editor ready", "editor"),
        ConsoleEntry::warn("Missing normal map", "import"),
        ConsoleEntry::error("Script build failed\nstderr: CS0103", "scripting"),
        ConsoleEntry::error("Script build failed\nstderr: CS0103", "scripting"),
    ];
    let visible = visible_log_entries(
        &snapshot,
        LogOptions {
            show_info: false,
            show_warn: true,
            show_error: true,
            collapse_duplicates: true,
        },
    );
    assert_eq!(
        visible.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
        vec![1, 2]
    );

    let row = log_row(2, &visible[1].1, true);
    assert_eq!(row.index, 2);
    assert_eq!(row.level.as_str(), "Error");
    assert_eq!(row.summary.as_str(), "Script build failed");
    assert_eq!(row.detail.as_str(), "Script build failed\nstderr: CS0103");
    assert!(row.selected);
}

#[test]
fn log_rows_include_derived_validation_diagnostics() {
    let mut state = acacia_editor::state::EditorState::default();
    state.set_component_manifest(acacia_api_manifest::DescriptorManifest::new());
    state.report_info("Editor ready", "editor");
    let mut node = node("player", "Player", None, 0);
    node.components.insert(
        "SpriteRenderer2D".to_string(),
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
    );

    assert_eq!(visible.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![1]);
    let row = log_row(visible[0].0, &visible[0].1, true);
    assert_eq!(row.index, 1);
    assert_eq!(row.level.as_str(), "Warn");
    assert_eq!(row.source.as_str(), "validation");
    assert!(row.detail.as_str().contains("SpriteRenderer2D"));
}

#[test]
fn debugger_rows_include_reload_state_policy_and_runtime_errors() {
    let mut snapshot = acacia_editor::state::EditorState::default().snapshot();
    snapshot.script_reload_state = ScriptReloadState::ReloadFailed;
    snapshot.script_change_policy = ScriptChangePolicy::StopPlayAndReload;
    snapshot.console_entries = vec![
        ConsoleEntry::error("play step failed\nstack: Update", "play"),
        ConsoleEntry::error("asset import failed", "import"),
    ];

    let rows = debugger_rows(&snapshot);
    assert_eq!(rows[0].section.as_str(), "Scripts");
    assert_eq!(rows[0].label.as_str(), "Reload state");
    assert_eq!(rows[0].value.as_str(), "Reload failed");
    assert_eq!(rows[0].severity.as_str(), "Error");
    assert_eq!(rows[1].value.as_str(), "Stop play and reload");
    assert!(rows.iter().any(|row| {
        row.section.as_str() == "Errors"
            && row.label.as_str() == "play"
            && row.value.as_str() == "play step failed"
    }));
    assert!(!rows.iter().any(|row| row.label.as_str() == "import"));
}

/// INVARIANT: the `Inspector` refresh hint must republish the asset-selection
/// strip (`set_asset_selection`), because the inspector header's path subtitle
/// reads `selected-asset-path` from it. An Inspector hint fires whenever the
/// inspector target changes — including the undo/redo of a `select_node`, which
/// emits `Inspector` (not `Assets`). Without this, undoing back to an asset
/// target leaves the header's path subtitle one refresh stale. The bridge
/// setters need a live window, so this asserts the wiring at the source level
/// (mirroring the popup-focus invariant tests in `main.rs`).
#[test]
fn inspector_hint_republishes_asset_selection_for_header_subtitle() {
    let src = include_str!("../../sinks.rs");
    let hints_fn = src
        .find("pub fn sync_hints(")
        .expect("sync_hints must exist");
    let body = &src[hints_fn..];
    let arm = body
        .find("EditorRefreshHint::Inspector =>")
        .expect("sync_hints must have an Inspector hint arm");
    // The arm body runs up to the next hint arm; the asset-selection refresh
    // must live inside it so it shares the inspector's refresh pass.
    let arm_body_start = body[arm..]
        .find('{')
        .map(|i| arm + i)
        .expect("Inspector arm must have a body");
    let next_arm = body[arm_body_start..]
        .find("EditorRefreshHint::")
        .map(|i| arm_body_start + i)
        .unwrap_or(body.len());
    let arm_body = &body[arm_body_start..next_arm];
    assert!(
        arm_body.contains("set_asset_selection("),
        "the Inspector refresh-hint arm must call set_asset_selection so the \
             header's selected-asset-path subtitle refreshes in the same pass as \
             the selection restore"
    );
}

/// INVARIANT (finding N4): once a mutating command clears the selection, the
/// viewport caption must agree with the "No selection" the inspector's own
/// status text shows the same instant. It must NOT fall back to
/// `viewport_status` -- a one-shot per-command message ("Deleted node: X",
/// "World saved.", ...) that a fresh `EditorState` already carries by default
/// ("No world loaded.") with no selection, which is exactly the shape that
/// used to leak through and disagree with the other status region.
#[test]
fn world_viewport_context_reports_no_selection_not_a_stale_status_message() {
    let snapshot = acacia_editor::state::EditorState::default().snapshot();
    assert!(snapshot.selected_node_ids.is_empty());
    assert!(snapshot.selected_node_name.is_empty());
    assert!(
        !snapshot.viewport_status.is_empty(),
        "the default state's transient status message must be non-empty for \
             this test to actually exercise the old stale-fallback bug"
    );

    let (_, detail, _, _) = world_viewport_context(&snapshot);

    assert_eq!(detail, "No selection");
}
