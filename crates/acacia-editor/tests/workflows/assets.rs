use super::*;

#[test]
fn project_asset_register_refresh_open_workflow() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/player.node_asset");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "node_asset").unwrap();

    assert!(service
        .register_asset("assets/custom/player.node_asset")
        .is_success());
    service.refresh_assets();
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    service.select_asset(&asset_id);
    service.open_selected_asset();

    assert!(service.snapshot().console_entries.iter().any(|entry| {
        entry.source == "assets"
            && entry.message == "Selected asset path: assets/custom/player.node_asset"
    }));

    let (reopened, _) = EditorService::open_project(&project_dir).unwrap();
    assert!(reopened
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/player.node_asset"));
}

#[test]
fn launcher_job_and_asset_lifecycle_workflow() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let recents = temp.path().join("recents.toml");
    let launcher = LauncherService::with_recents_path(&recents);

    let created = launcher.create_project(&project_dir, None).unwrap();
    assert_eq!(created.action, LauncherProjectAction::Created);
    assert_eq!(created.recent_projects.len(), 1);

    let (mut service, _) = EditorService::open_project(&project_dir).unwrap();
    let asset_path = project_dir.join("assets/custom/enemy.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "enemy").unwrap();
    let job_id = service.enqueue_job_request(
        EditorJobRequest::new(EditorJobKind::ImportAssets, "Import assets").with_operation(
            EditorJobOperation::ImportAsset("assets/custom/enemy.txt".to_string()),
        ),
    );
    assert!(service.run_job(job_id).is_success());

    let jobs = service.jobs();
    assert_eq!(jobs[0].status, EditorJobStatus::Succeeded);
    assert_eq!(jobs[0].progress_percent, 100);
    assert!(service
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/enemy.txt"
            && asset.lifecycle_state == AssetLifecycleState::Imported));

    let opened = launcher.open_project(&project_dir).unwrap();
    assert_eq!(opened.action, LauncherProjectAction::Opened);
    assert_eq!(opened.recent_projects.len(), 1);
    assert_eq!(opened.recent_projects[0].name, "sample-project");
    assert_eq!(
        opened.recent_projects[0].path,
        project_dir.canonicalize().unwrap().display().to_string()
    );
}
