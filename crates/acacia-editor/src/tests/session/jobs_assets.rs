use super::*;

#[test]
fn session_runs_queued_noop_jobs() {
    let mut session = EditorSession::new();
    let job_id = session.enqueue_job_request(EditorJobRequest::new(
        EditorJobKind::Custom("noop".to_string()),
        "No-op",
    ));

    let result = session.run_next_job();

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert_eq!(session.jobs()[0].id, job_id);
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Succeeded);
    assert_eq!(session.jobs()[0].progress_percent, 100);
}

#[test]
fn session_run_job_executes_save_world_operation() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let root_id = session.snapshot().nodes[0].id.clone();
    session.select_node(&root_id);
    session.rename_selected_node("Player");
    let job_id = session.enqueue_job_request(
        EditorJobRequest::new(EditorJobKind::SaveWorld, "Save world").with_operation(EditorJobOperation::SaveWorld),
    );

    let result = session.run_job(job_id);

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Jobs));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Console));
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Succeeded);
    assert!(!session.snapshot().is_world_dirty);

    let (reopened, _) = EditorSession::open_project(&project_dir, None).unwrap();
    assert_eq!(reopened.snapshot().nodes[0].name, "Player");
}

#[test]
fn session_run_job_reports_operation_failures() {
    let mut session = EditorSession::new();
    let job_id = session.enqueue_job_request(
        EditorJobRequest::new(EditorJobKind::SaveWorld, "Save world").with_operation(EditorJobOperation::SaveWorld),
    );

    let result = session.run_job(job_id);

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Failed);
    assert_eq!(session.jobs()[0].error_kind, Some(EditorCommandErrorKind::Project));
}

#[test]
fn session_run_job_respects_cancelled_jobs() {
    let mut session = EditorSession::new();
    let job_id = session.enqueue_job(EditorJobKind::BuildScripts, "Build scripts");
    session.start_job(job_id);
    session.cancel_job(job_id);

    let result = session.run_job(job_id);

    assert_eq!(result.status, EditorCommandStatus::NoOp);
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Cancelled);
}

#[test]
fn session_imports_and_reimports_assets() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/data.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "v1").unwrap();

    let imported = session.import_asset("assets/custom/data.txt");

    assert_eq!(imported.status, EditorCommandStatus::Succeeded);
    let asset = session
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == "assets/custom/data.txt")
        .unwrap();
    assert_eq!(asset.kind, "acacia.loader.text");
    assert_eq!(asset.lifecycle_state, crate::state::AssetLifecycleState::Imported);
    let asset_id = asset.id.parse().unwrap();
    let target = acacia_asset::ImportTarget::default();
    let store = acacia_asset::ProjectImportStore::open(&project_dir).unwrap();
    let output = store
        .manifest(&target)
        .unwrap()
        .output(asset_id)
        .expect("import records the exact output");
    let expected_object_path = store.object_path(&output.object_sha256);
    let object_path = store.output_path(&target, asset_id).unwrap().expect("validated output");
    assert_eq!(object_path, expected_object_path);
    assert!(object_path.is_file());

    std::fs::write(&asset_path, "changed").unwrap();
    session.refresh_assets();
    let stale = session
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == "assets/custom/data.txt")
        .unwrap();
    assert_eq!(stale.lifecycle_state, crate::state::AssetLifecycleState::ImportStale);

    let reimported = session.reimport_asset(&stale.id);
    assert_eq!(reimported.status, EditorCommandStatus::Succeeded);
    let refreshed = session
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == "assets/custom/data.txt")
        .unwrap();
    assert_eq!(refreshed.lifecycle_state, crate::state::AssetLifecycleState::Imported);
}

#[test]
fn session_creates_asset_folder_on_disk() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();

    let result = session.create_asset_folder("textures", "ui");

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert_eq!(result.message, "Created asset folder textures/ui.");
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Assets));
    assert!(project_dir.join("assets/textures/ui").is_dir());
}

#[test]
fn session_create_asset_folder_into_root_creates_named_folder() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();

    let result = session.create_asset_folder("", "headless");

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert_eq!(result.message, "Created asset folder headless.");
    assert!(project_dir.join("assets/headless").is_dir());
}

#[test]
fn session_create_asset_folder_rejects_empty_name() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();

    let result = session.create_asset_folder("", "");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Validation));
    assert_eq!(result.message, "Asset folder path cannot be empty.");
}

#[test]
fn session_create_asset_folder_rejects_traversal_segments() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();

    let result = session.create_asset_folder("textures", "..");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Validation));
    assert!(result.message.starts_with("Invalid asset folder path"));
}

#[test]
fn session_create_asset_folder_requires_open_project() {
    let mut session = EditorSession::new();

    let result = session.create_asset_folder("", "headless");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Project));
    assert_eq!(result.message, "No project is open.");
}

#[test]
fn session_runs_stale_asset_reimport_jobs() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/job.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "job").unwrap();
    assert!(session.import_asset("assets/custom/job.txt").is_success());
    std::fs::write(&asset_path, "changed").unwrap();
    let job_id = session.enqueue_job_request(
        EditorJobRequest::new(EditorJobKind::ImportAssets, "Reimport stale assets")
            .with_operation(EditorJobOperation::ReimportStaleAssets),
    );

    let result = session.run_job(job_id);

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert_eq!(session.jobs()[0].status, EditorJobStatus::Succeeded);
    assert!(
        session
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/job.txt"
                && asset.lifecycle_state == crate::state::AssetLifecycleState::Imported)
    );
}

#[test]
fn session_reimports_stale_assets() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/stale.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "v1").unwrap();
    session.import_asset("assets/custom/stale.txt");

    std::fs::write(&asset_path, "changed").unwrap();
    session.refresh_assets();
    let result = session.reimport_stale_assets();

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(
        session
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/stale.txt"
                && asset.lifecycle_state == crate::state::AssetLifecycleState::Imported)
    );
}

#[test]
fn stale_asset_sources_name_the_sources_changed_since_their_import() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    for name in ["assets/first.txt", "assets/second.txt"] {
        std::fs::write(project_dir.join(name), "v1").unwrap();
        assert!(session.import_asset(name).is_success());
    }
    assert_eq!(session.stale_asset_sources().unwrap(), Vec::<String>::new());

    std::fs::write(project_dir.join("assets/second.txt"), "changed").unwrap();

    assert_eq!(session.stale_asset_sources().unwrap(), ["assets/second.txt"]);
    assert!(
        session.assets().iter().any(|asset| asset.path == "assets/second.txt"
            && asset.lifecycle_state != crate::state::AssetLifecycleState::Imported),
        "looking for them shows them as out of date"
    );

    let refused = EditorSession::new().stale_asset_sources().unwrap_err();
    assert_eq!(refused.status, EditorCommandStatus::Failed);
}

#[test]
fn session_undo_redo_restores_renamed_asset_files() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/player.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "player").unwrap();
    session.register_asset("assets/custom/player.txt");
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .unwrap()
        .id
        .clone();

    let renamed = session.rename_asset(&asset_id, "hero.txt");
    assert_eq!(renamed.status, EditorCommandStatus::Succeeded);
    assert!(!project_dir.join("assets/custom/player.txt").exists());
    assert_eq!(
        std::fs::read_to_string(project_dir.join("assets/custom/hero.txt")).unwrap(),
        "player"
    );

    let undone = session.undo();
    assert_eq!(undone.status, EditorCommandStatus::Succeeded);
    assert!(project_dir.join("assets/custom/player.txt").exists());
    assert!(!project_dir.join("assets/custom/hero.txt").exists());
    assert!(
        session
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/player.txt")
    );

    let redone = session.redo();
    assert_eq!(redone.status, EditorCommandStatus::Succeeded);
    assert!(project_dir.join("assets/custom/hero.txt").exists());
    assert!(!project_dir.join("assets/custom/player.txt").exists());
}
