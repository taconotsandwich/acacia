use super::*;
use acacia_asset::RuntimeRole;

#[test]
fn session_jobs_track_queue_progress_and_completion() {
    let mut session = EditorSession::new();

    let job_id = session.enqueue_job(EditorJobKind::BuildScripts, "Build scripts");
    assert_eq!(job_id.value(), 1);
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Queued);
    assert!(session.jobs()[0].queued_at_ms > 0);
    assert_eq!(session.jobs()[0].started_at_ms, None);
    assert_eq!(session.jobs()[0].duration_ms, None);

    let started = session.start_job(job_id);
    assert_eq!(started.status, EditorCommandStatus::Succeeded);
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Running);
    assert!(session.jobs()[0].started_at_ms.is_some());
    assert_eq!(session.jobs()[0].duration_ms, None);

    let progressed = session.update_job_progress(job_id, 42, "Compiling scripts.");
    assert_eq!(progressed.status, EditorCommandStatus::Succeeded);
    assert_eq!(session.jobs()[0].progress_percent, 42);
    assert_eq!(session.jobs()[0].message, "Compiling scripts.");

    let completed = session.complete_job(job_id, "Scripts built.");
    assert_eq!(completed.status, EditorCommandStatus::Succeeded);
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Succeeded);
    assert_eq!(session.jobs()[0].progress_percent, 100);
    assert_eq!(session.jobs()[0].message, "Scripts built.");
    assert!(session.jobs()[0].duration_ms.is_some_and(|ms| ms >= 0.0));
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

    let failed = session.fail_job(job_id, EditorCommandErrorKind::ExternalTool, "Scanner failed.");

    assert_eq!(failed.status, EditorCommandStatus::Failed);
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Failed);
    assert_eq!(session.jobs()[0].error_kind, Some(EditorCommandErrorKind::ExternalTool));
    assert_eq!(session.jobs()[0].message, "Scanner failed.");
}

#[test]
fn prepare_build_scripts_params_uses_open_project_dir() {
    let params =
        project::prepare_build_scripts_params("/tmp/example-project").expect("a non-empty path should prepare params");
    assert_eq!(
        params,
        project::BuildScriptsParams {
            project_dir: std::path::PathBuf::from("/tmp/example-project"),
            role: RuntimeRole::Client,
        }
    );
}

#[test]
fn prepare_build_scripts_params_rejects_no_open_project() {
    let err = project::prepare_build_scripts_params("").expect_err("an empty path means no open project");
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
        editor_metadata: Some(project::EditorScriptMetadata {
            behaviors: vec![
                crate::state::ScriptBehaviorEntry::managed(
                    "Game.Player".to_string(),
                    "Player".to_string(),
                    7,
                    0,
                    crate::state::NodeDimension::General,
                )
                .unwrap(),
            ],
            reference_metadata: crate::state::SerializedReferenceEditorMetadata::from_field_map(
                &acacia_script_fields::field_map::FieldMapResource::new(),
            ),
            descriptor_warning: None,
            descriptor_level: None,
        }),
        info_message: "C# scripts built to /tmp/out.".to_string(),
        script_assembly_path: Some(std::path::PathBuf::from("/tmp/out/GameAssembly.dll")),
    };
    let result = session.apply_script_build_result(Ok(outcome));

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    let snapshot = session.snapshot();
    assert!(!snapshot.are_scripts_dirty);
    assert!(
        snapshot
            .console_entries
            .iter()
            .any(|entry| entry.source == "scripting" && entry.message == "C# scripts built to /tmp/out.")
    );
    assert_eq!(snapshot.script_behaviors.len(), 1);
    assert_eq!(snapshot.script_behaviors[0].simple_name, "Player");
}

#[test]
fn apply_script_build_result_surfaces_descriptor_warning() {
    // A successful build that produced behaviours but no usable field
    // descriptors must still warn the user (not silently show field-less
    // scripts), alongside the success info line.
    let mut session = EditorSession::new();
    let warning = "script field descriptors (descriptor_manifest.json) were not found; run \
                   Build Scripts."
        .to_string();
    let outcome = project::BuildOutcome {
        output_dir: std::path::PathBuf::from("/tmp/out"),
        editor_metadata: Some(project::EditorScriptMetadata {
            behaviors: Vec::new(),
            reference_metadata: crate::state::SerializedReferenceEditorMetadata::from_field_map(
                &acacia_script_fields::field_map::FieldMapResource::new(),
            ),
            descriptor_warning: Some(warning.clone()),
            descriptor_level: Some(crate::state::ConsoleLevel::Warn),
        }),
        info_message: "C# scripts built to /tmp/out.".to_string(),
        script_assembly_path: Some(std::path::PathBuf::from("/tmp/out/GameAssembly.dll")),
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
fn descriptor_report_waits_for_script_build_jobs_and_reload_to_finish() {
    let mut session = EditorSession::new();
    let message = "descriptor_manifest.json parse error: expected value";
    let job_id = session.enqueue_job(EditorJobKind::BuildScripts, "Build scripts");

    session.report_script_descriptor_status(Some(crate::state::ConsoleLevel::Error), Some(message));
    assert_eq!(descriptor_error_count(&session), 0);
    session.start_job(job_id);
    session.report_script_descriptor_status(Some(crate::state::ConsoleLevel::Error), Some(message));
    assert_eq!(descriptor_error_count(&session), 0);

    session.complete_job(job_id, "Scripts built.");
    session.set_script_reload_state(ScriptReloadState::Building);
    session.report_script_descriptor_status(Some(crate::state::ConsoleLevel::Error), Some(message));
    assert_eq!(descriptor_error_count(&session), 0);
    session.set_script_reload_state(ScriptReloadState::Idle);
    session.report_script_descriptor_status(Some(crate::state::ConsoleLevel::Error), Some(message));
    assert_eq!(descriptor_error_count(&session), 1);
}

#[test]
fn broken_descriptor_report_is_emitted_once_across_rebuilds() {
    let mut session = EditorSession::new();
    let reason = "parse error: expected value at line 1 column 1";
    let outcome = descriptor_build_outcome(crate::state::ConsoleLevel::Error, reason);
    let job_id = session.enqueue_job(EditorJobKind::BuildScripts, "Build scripts");
    session.start_job(job_id);
    session.set_script_reload_state(ScriptReloadState::Building);

    session.apply_script_build_result(Ok(outcome.clone()));
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Running);
    assert_eq!(descriptor_error_count(&session), 0);
    session.complete_job(job_id, "Scripts built.");
    session.flush_pending_script_descriptor_status();
    session.apply_script_build_result(Ok(outcome));

    let messages = session
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| {
            entry.source == "scripting"
                && entry.level == crate::state::ConsoleLevel::Error
                && entry.message.contains("descriptor_manifest.json")
        })
        .map(|entry| entry.message.clone())
        .collect::<Vec<_>>();
    assert_eq!(messages.len(), 1);
    assert!(messages[0].contains(reason));
}

#[test]
fn apply_script_build_result_keeps_native_behaviors() {
    // A C# build reports C# behaviours only. Installing its manifest must leave the
    // project's Rust scripts in the attach list - before, they vanished until the
    // project was reopened.
    let mut state = EditorState::default();
    state.set_native_script_behaviors(vec![native_behavior_entry()]);
    let mut session = EditorSession::from_state(state);

    let result = session.apply_script_build_result(Ok(managed_build_outcome()));

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert_eq!(behavior_names(&session), vec!["Game.Player", "my_game::Spinner"]);
}

/// A project with a registered text asset renamed through the asset journal,
/// then a node created, so the history holds an asset step under a world step.
fn project_with_asset_and_world_steps() -> (tempfile::TempDir, std::path::PathBuf, EditorSession) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let source = project_dir.join("assets/custom/player.txt");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, "player").unwrap();
    session.register_asset("assets/custom/player.txt");
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .unwrap()
        .id
        .clone();
    assert!(session.rename_asset(&asset_id, "hero.txt").is_success());
    assert!(session.create_node().is_success());
    (temp, project_dir, session)
}

#[test]
fn a_script_build_that_replaces_no_asset_row_keeps_the_undo_history() {
    let (_temp, project_dir, mut session) = project_with_asset_and_world_steps();
    let nodes = session.snapshot().nodes.len();

    assert!(
        session
            .apply_script_build_result(Ok(managed_build_outcome()))
            .is_success()
    );

    assert!(session.undo().is_success());
    assert_eq!(session.snapshot().nodes.len(), nodes - 1);
    assert!(session.undo().is_success(), "the asset rename undoes too");
    assert!(project_dir.join("assets/custom/player.txt").exists());
    assert!(!project_dir.join("assets/custom/hero.txt").exists());
}

#[test]
fn a_script_build_that_replaces_asset_rows_keeps_only_the_world_steps() {
    let (_temp, project_dir, mut session) = project_with_asset_and_world_steps();
    let nodes = session.snapshot().nodes.len();
    std::fs::write(
        project_dir.join("assets/custom/Enemy.cs"),
        "public sealed class Enemy { }\n",
    )
    .unwrap();

    assert!(
        session
            .apply_script_build_result(Ok(managed_build_outcome()))
            .is_success()
    );

    assert!(
        session
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/Enemy.cs"),
        "the refresh registered the new script"
    );
    assert!(session.undo().is_success());
    assert_eq!(session.snapshot().nodes.len(), nodes - 1);
    assert_eq!(session.undo().status, EditorCommandStatus::NoOp);
    assert!(project_dir.join("assets/custom/hero.txt").exists());
}

#[test]
fn reload_native_script_behaviors_installs_the_manifest_on_disk() {
    let temp = tempfile::tempdir().unwrap();
    let spinner = native_behavior_entry();
    write_native_manifest(
        temp.path(),
        &serde_json::json!({
            "schemaVersion": acacia_script_fields::field_map::BEHAVIOR_MANIFEST_SCHEMA,
            "behaviors": [{
                "fullName": spinner.full_name,
                "name": spinner.simple_name,
                "typeId": spinner.type_id,
                "callbackMask": spinner.callback_mask,
                "descriptor": spinner.descriptor,
            }],
        })
        .to_string(),
    );
    let mut state = EditorState::default();
    state.set_project("demo", temp.path().display().to_string(), "ready");
    state.set_script_behavior_manifest(vec![managed_behavior_entry()], None);
    let mut session = EditorSession::from_state(state);

    let result = session.reload_native_script_behaviors();

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    assert_eq!(behavior_names(&session), vec!["Game.Player", "my_game::Spinner"]);
}

#[test]
fn reload_native_script_behaviors_warns_on_a_broken_manifest() {
    // A malformed native manifest must not take the C# half of the attach list
    // down with it, and must not fail the command that triggered the reload.
    let temp = tempfile::tempdir().unwrap();
    write_native_manifest(temp.path(), "{ not json");
    let mut state = EditorState::default();
    state.set_project("demo", temp.path().display().to_string(), "ready");
    state.set_script_behavior_manifest(vec![managed_behavior_entry()], None);
    let mut session = EditorSession::from_state(state);

    let result = session.reload_native_script_behaviors();

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert_eq!(behavior_names(&session), vec!["Game.Player"]);
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.source == "scripting" && entry.level == crate::state::ConsoleLevel::Warn)
    );
}

fn behavior_names(session: &EditorSession) -> Vec<String> {
    session
        .snapshot()
        .script_behaviors
        .into_iter()
        .map(|behavior| behavior.full_name)
        .collect()
}

fn native_behavior_entry() -> crate::state::ScriptBehaviorEntry {
    crate::state::ScriptBehaviorEntry {
        full_name: "my_game::Spinner".to_string(),
        simple_name: "Spinner".to_string(),
        type_id: 9,
        callback_mask: 1,
        descriptor: acacia_api_desc::component_descriptor!(
            acacia_api_desc::DescriptorKey::new("script://Rust/my_game::Spinner").unwrap(),
            "Spinner",
            "Spinner",
            acacia_api_desc::ComponentCategory::Scripting,
            acacia_api_desc::ComponentClassification::authoring(),
            acacia_api_desc::ComponentDimension::Any,
        ),
        former_names: Vec::new(),
    }
}

fn managed_behavior_entry() -> crate::state::ScriptBehaviorEntry {
    crate::state::ScriptBehaviorEntry::managed(
        "Game.Player".to_string(),
        "Player".to_string(),
        7,
        0,
        crate::state::NodeDimension::General,
    )
    .unwrap()
}

fn managed_build_outcome() -> project::BuildOutcome {
    project::BuildOutcome {
        output_dir: std::path::PathBuf::from("/tmp/out"),
        editor_metadata: Some(project::EditorScriptMetadata {
            behaviors: vec![managed_behavior_entry()],
            reference_metadata: crate::state::SerializedReferenceEditorMetadata::from_field_map(
                &acacia_script_fields::field_map::FieldMapResource::new(),
            ),
            descriptor_warning: None,
            descriptor_level: None,
        }),
        info_message: "C# scripts built to /tmp/out.".to_string(),
        script_assembly_path: Some(std::path::PathBuf::from("/tmp/out/GameAssembly.dll")),
    }
}

fn descriptor_build_outcome(level: crate::state::ConsoleLevel, reason: &str) -> project::BuildOutcome {
    let mut outcome = managed_build_outcome();
    let message = format!(
        "script field descriptors at /tmp/out/descriptor_manifest.json could not be loaded: \
         {reason}; run Build Scripts."
    );
    let metadata = outcome.editor_metadata.as_mut().unwrap();
    metadata.descriptor_warning = Some(message.clone());
    metadata.descriptor_level = Some(level);
    outcome
}

fn descriptor_error_count(session: &EditorSession) -> usize {
    session
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.source == "scripting" && entry.level == crate::state::ConsoleLevel::Error)
        .count()
}

/// A server's build makes nothing the editor holds: the behaviours of the
/// client's last build and the unsaved mark stay.
#[test]
fn a_server_build_leaves_the_editors_script_state_alone() {
    let mut state = EditorState::default();
    state.set_script_behavior_manifest(vec![managed_behavior_entry()], None);
    state.mark_scripts_dirty();
    let mut session = EditorSession::from_state(state);
    session.set_script_reload_state(ScriptReloadState::ReloadPending);
    let before = session.snapshot();

    let result = session.apply_script_build_result(Ok(project::BuildOutcome {
        output_dir: std::path::PathBuf::from("/tmp/server"),
        editor_metadata: None,
        info_message: "The server's C# scripts built to /tmp/server.".to_string(),
        script_assembly_path: Some(std::path::PathBuf::from("/tmp/server/GameAssembly.dll")),
    }));

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert_eq!(result.message, "The server's C# scripts built.");
    assert_eq!(result.refresh_hints, [EditorRefreshHint::Console]);
    assert_eq!(
        session.script_reload_state(),
        ScriptReloadState::ReloadPending,
        "the client's scripts still wait for their reload"
    );
    let after = session.snapshot();
    assert_eq!(after.script_behaviors, before.script_behaviors);
    assert!(after.are_scripts_dirty);
    assert_eq!(after.console_entries.len(), before.console_entries.len() + 1);
    let last = after.console_entries.last().unwrap();
    assert_eq!(last.source, "scripting");
    assert_eq!(last.message, "The server's C# scripts built to /tmp/server.");
}

/// A failed build of the server says so, and is the failure it wraps.
#[test]
fn a_failed_server_build_names_the_server() {
    let mut session = EditorSession::new();
    let result = session.apply_script_build_result(Err(EditorProjectError::ServerBuildFailed(Box::new(
        EditorProjectError::EnginePackageDisabled("acacia-script-cs"),
    ))));

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Validation));
    assert!(
        result
            .message
            .starts_with("Script build failed: the server build failed: "),
        "{}",
        result.message
    );
    assert_eq!(session.script_reload_state(), ScriptReloadState::Idle);
}

/// Write the native behaviour manifest where the editor reads it from.
fn write_native_manifest(project_dir: &std::path::Path, json: &str) {
    let scripts_dir = project_dir.join("builds/editor/debug/scripts-native");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(scripts_dir.join("native_behavior_manifest.json"), json).unwrap();
}

#[test]
fn apply_script_build_result_failure_reports_error() {
    let mut session = EditorSession::new();
    let result = session.apply_script_build_result(Err(EditorProjectError::DotnetBuildFailed("boom".to_string())));

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::ExternalTool));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| { entry.source == "scripting" && entry.message.starts_with("Script build failed:") })
    );
}

fn run_job(id: &str, status: EditorJobStatus) -> RunJobSnapshot {
    RunJobSnapshot {
        id: id.into(),
        label: format!("Run {id}"),
        status,
        progress_percent: 0,
        message: String::new(),
        queued_at_ms: 1,
        started_at_ms: None,
        duration_ms: None,
    }
}

fn shown(session: &EditorSession) -> Vec<String> {
    let snapshot = session.snapshot();
    snapshot.run_jobs.into_iter().map(|job| job.id).collect()
}

#[test]
fn clearing_finished_run_jobs_keeps_the_active_ones_and_every_session_job() {
    let mut session = EditorSession::new();
    let work = session.enqueue_job(EditorJobKind::ImportAssets, "Import");
    session.complete_job(work, "Imported.");
    for (id, status) in [
        ("queued", EditorJobStatus::Queued),
        ("succeeded", EditorJobStatus::Succeeded),
        ("running", EditorJobStatus::Running),
        ("failed", EditorJobStatus::Failed),
        ("cancelled", EditorJobStatus::Cancelled),
    ] {
        session.add_run_job(run_job(id, status));
    }
    let result = session.clear_finished_run_jobs();
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert_eq!(result.refresh_hints, vec![EditorRefreshHint::Jobs]);
    assert_eq!(shown(&session), ["queued", "running"]);
    assert_eq!(session.snapshot().jobs.len(), 1);
}

#[test]
fn a_run_job_is_updated_only_while_it_is_shown() {
    let mut session = EditorSession::new();
    session.add_run_job(run_job("first", EditorJobStatus::Queued));
    session.add_run_job(run_job("second", EditorJobStatus::Queued));
    assert!(!session.update_run_job(run_job("second", EditorJobStatus::Queued)));
    assert!(session.update_run_job(run_job("second", EditorJobStatus::Running)));
    assert_eq!(session.run_jobs()[0].status, EditorJobStatus::Queued);
    assert_eq!(session.run_jobs()[1].status, EditorJobStatus::Running);

    session.remove_run_job("second");
    assert!(!session.update_run_job(run_job("second", EditorJobStatus::Succeeded)));
    assert_eq!(shown(&session), ["first"]);
}

#[test]
fn one_finished_job_is_forgotten_and_an_active_one_is_kept() {
    let mut session = EditorSession::new();
    let first = session.enqueue_job(EditorJobKind::ImportAssets, "First");
    let second = session.enqueue_job(EditorJobKind::ImportAssets, "Second");
    session.start_job(first);
    session.complete_job(first, "Imported.");
    session.forget_finished_job(first);
    session.forget_finished_job(second);
    let remaining: Vec<EditorJobId> = session.jobs().iter().map(|job| job.id).collect();
    assert_eq!(remaining, vec![second]);
}

#[test]
fn a_failed_job_keeps_what_it_made_and_a_finished_one_takes_no_more() {
    let mut session = EditorSession::new();
    let job = session.enqueue_job(EditorJobKind::Custom("ProjectRoute".into()), "Check");
    session.start_job(job);
    let report = serde_json::json!({"errors":2});
    session.fail_job_with_result(
        job,
        EditorCommandErrorKind::ExternalTool,
        "2 files are broken.",
        report.clone(),
    );
    let failed = session.job(job).unwrap();
    assert_eq!(failed.status, EditorJobStatus::Failed);
    assert_eq!(failed.error_kind, Some(EditorCommandErrorKind::ExternalTool));
    assert_eq!(failed.message, "2 files are broken.");
    assert_eq!(failed.result, Some(report));

    let cancelled = session.enqueue_job(EditorJobKind::Custom("ProjectRoute".into()), "Check");
    session.start_job(cancelled);
    session.cancel_job(cancelled);
    let late = serde_json::json!({"errors":0});
    session.fail_job_with_result(cancelled, EditorCommandErrorKind::ExternalTool, "Late.", late);
    let cancelled = session.job(cancelled).unwrap();
    assert_eq!((cancelled.status, cancelled.result), (EditorJobStatus::Cancelled, None));
}

#[test]
fn the_jobs_queued_since_one_was_seen_are_listed_in_order() {
    let mut session = EditorSession::new();
    let first = session.enqueue_job(EditorJobKind::ImportAssets, "First");
    let second = session.enqueue_job(EditorJobKind::BuildScripts, "Second");
    let third = session.enqueue_job(EditorJobKind::SaveWorld, "Third");
    let after = |seen| -> Vec<EditorJobId> { session.jobs_after(seen).iter().map(|job| job.id).collect() };
    assert_eq!(after(None), vec![first, second, third]);
    assert_eq!(after(Some(first)), vec![second, third]);
    assert!(after(Some(third)).is_empty());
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
