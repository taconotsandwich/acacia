use super::*;

#[test]
fn session_jobs_track_queue_progress_and_completion() {
    let mut session = EditorSession::new();

    let job_id = session.enqueue_job(EditorJobKind::BuildScripts, "Build scripts");
    assert_eq!(job_id.as_u64(), 1);
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Queued);

    let started = session.start_job(job_id);
    assert_eq!(started.status, EditorCommandStatus::Succeeded);
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Running);

    let progressed = session.update_job_progress(job_id, 42, "Compiling scripts.");
    assert_eq!(progressed.status, EditorCommandStatus::Succeeded);
    assert_eq!(session.jobs()[0].progress_percent, 42);
    assert_eq!(session.jobs()[0].message, "Compiling scripts.");

    let completed = session.complete_job(job_id, "Scripts built.");
    assert_eq!(completed.status, EditorCommandStatus::Succeeded);
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Succeeded);
    assert_eq!(session.jobs()[0].progress_percent, 100);
    assert_eq!(session.jobs()[0].message, "Scripts built.");
}

#[test]
fn session_jobs_report_missing_and_terminal_transitions() {
    let mut session = EditorSession::new();
    let missing = session.start_job(EditorJobId(404));
    assert_eq!(missing.status, EditorCommandStatus::Failed);
    assert_eq!(missing.error_kind, Some(EditorCommandErrorKind::Validation));

    let job_id = session.enqueue_job(EditorJobKind::ImportAssets, "Import assets");
    let cancelled = session.cancel_job(job_id);
    assert_eq!(cancelled.status, EditorCommandStatus::Succeeded);
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Cancelled);

    let restart = session.start_job(job_id);
    assert_eq!(restart.status, EditorCommandStatus::NoOp);
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Cancelled);
}

#[test]
fn session_jobs_capture_failures() {
    let mut session = EditorSession::new();
    let job_id = session.enqueue_job(EditorJobKind::Custom("scan".to_string()), "Scan assets");

    let failed = session.fail_job(
        job_id,
        EditorCommandErrorKind::ExternalTool,
        "Scanner failed.",
    );

    assert_eq!(failed.status, EditorCommandStatus::Failed);
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Failed);
    assert_eq!(
        session.jobs()[0].error_kind,
        Some(EditorCommandErrorKind::ExternalTool)
    );
    assert_eq!(session.jobs()[0].message, "Scanner failed.");
}

#[test]
fn prepare_build_scripts_params_uses_open_project_dir() {
    let params = project::prepare_build_scripts_params("/tmp/example-project")
        .expect("a non-empty path should prepare params");
    assert_eq!(
        params.project_dir,
        std::path::PathBuf::from("/tmp/example-project")
    );
}

#[test]
fn prepare_build_scripts_params_rejects_no_open_project() {
    let err =
        project::prepare_build_scripts_params("").expect_err("an empty path means no open project");
    assert!(matches!(err, EditorProjectError::NoOpenProject));
}

#[test]
fn apply_script_build_result_success_marks_scripts_saved_and_reports_info() {
    let mut state = EditorState::default();
    state.mark_scripts_dirty();
    assert!(state.snapshot().are_scripts_dirty);
    let mut session = EditorSession::from_state(state);

    let outcome = project::BuildOutcome {
        output_dir: std::path::PathBuf::from("/tmp/out"),
        behaviors: vec![crate::state::ScriptBehaviorEntry {
            full_name: "Game.Player".to_string(),
            simple_name: "Player".to_string(),
            type_id: 7,
            callback_mask: 0,
            dimension: crate::state::ScriptDimension::General,
            fields: Vec::new(),
        }],
        reference_metadata: crate::state::SerializedReferenceEditorMetadata::from_field_map(
            &acacia_scripting_core::field_map::FieldMapResource::new(),
        ),
        info_message: "C# scripts built to /tmp/out.".to_string(),
        descriptor_warning: None,
        script_assembly_path: std::path::PathBuf::from("/tmp/out/GameAssembly.dll"),
    };
    let result = session.apply_script_build_result(Ok(outcome));

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    let snapshot = session.snapshot();
    assert!(!snapshot.are_scripts_dirty);
    assert!(snapshot.console_entries.iter().any(
        |entry| entry.source == "scripting" && entry.message == "C# scripts built to /tmp/out."
    ));
    assert_eq!(snapshot.script_behaviors.len(), 1);
    assert_eq!(snapshot.script_behaviors[0].simple_name, "Player");
}

#[test]
fn apply_script_build_result_surfaces_descriptor_warning() {
    // A successful build that produced behaviours but no usable field
    // descriptors must still warn the user (not silently show field-less
    // scripts), alongside the success info line.
    let mut session = EditorSession::new();
    let outcome = project::BuildOutcome {
        output_dir: std::path::PathBuf::from("/tmp/out"),
        behaviors: Vec::new(),
        reference_metadata: crate::state::SerializedReferenceEditorMetadata::from_field_map(
            &acacia_scripting_core::field_map::FieldMapResource::new(),
        ),
        info_message: "C# scripts built to /tmp/out.".to_string(),
        descriptor_warning: Some(
            "script field descriptors (descriptor_manifest.json) were not found; run \
                 Build Scripts."
                .to_string(),
        ),
        script_assembly_path: std::path::PathBuf::from("/tmp/out/GameAssembly.dll"),
    };
    let result = session.apply_script_build_result(Ok(outcome));

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let snapshot = session.snapshot();
    assert!(snapshot.console_entries.iter().any(|entry| {
        entry.source == "scripting"
            && entry.level == crate::state::ConsoleLevel::Warn
            && entry.message.contains("descriptor_manifest.json")
    }));
}

#[test]
fn apply_script_build_result_failure_reports_error() {
    let mut session = EditorSession::new();
    let result = session.apply_script_build_result(Err(EditorProjectError::DotnetBuildFailed(
        "boom".to_string(),
    )));

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(
        result.error_kind,
        Some(EditorCommandErrorKind::ExternalTool)
    );
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    assert!(session.snapshot().console_entries.iter().any(|entry| {
        entry.source == "scripting" && entry.message.starts_with("Script build failed:")
    }));
}

#[test]
fn clear_finished_jobs_retains_active_and_drops_terminal() {
    let mut session = EditorSession::new();
    let queued = session.enqueue_job(EditorJobKind::BuildScripts, "Queued build");
    let running = session.enqueue_job(EditorJobKind::SaveWorld, "Running save");
    session.start_job(running);
    let done = session.enqueue_job(EditorJobKind::ImportAssets, "Done import");
    session.start_job(done);
    session.complete_job(done, "Imported.");
    let failed = session.enqueue_job(EditorJobKind::Custom("scan".to_string()), "Failed scan");
    session.start_job(failed);
    session.fail_job(failed, EditorCommandErrorKind::ExternalTool, "Boom.");

    assert_eq!(session.jobs().len(), 4);
    let result = session.clear_finished_jobs();
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Jobs));

    let remaining: Vec<EditorJobId> = session.jobs().iter().map(|job| job.id).collect();
    assert_eq!(remaining, vec![queued, running]);
    // The parallel job-operation list is trimmed in lockstep with the queue.
    let snapshot = session.snapshot();
    assert_eq!(snapshot.jobs.len(), 2);
}

#[test]
fn snapshot_includes_live_jobs() {
    let mut session = EditorSession::new();
    assert!(session.snapshot().jobs.is_empty());
    let job_id = session.enqueue_job(EditorJobKind::BuildScripts, "Build scripts");
    let snapshot = session.snapshot();
    assert_eq!(snapshot.jobs.len(), 1);
    assert_eq!(snapshot.jobs[0].id, job_id);
    assert_eq!(snapshot.jobs[0].kind, EditorJobKind::BuildScripts);
    assert_eq!(snapshot.jobs[0].status, EditorJobStatus::Queued);
}
