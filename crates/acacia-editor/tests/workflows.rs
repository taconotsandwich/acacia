use acacia_editor::{
    host::{EditorHost, EditorHostRequest, EditorHostValue},
    recent::{LauncherProjectAction, LauncherService},
    service::{
        EditorJobKind, EditorJobOperation, EditorJobRequest, EditorJobStatus, EditorService,
    },
    state::AssetLifecycleState,
};

#[test]
fn project_script_attach_save_reopen_workflow() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir).unwrap();
    let root_id = service.snapshot().scene_nodes[0].id.clone();

    service.select_node(&root_id);
    assert!(service.create_script_asset("PlayerController").is_success());
    assert!(service
        .attach_script_to_selected_node("PlayerController")
        .is_success());
    service.save_scene();

    let (reopened, _) = EditorService::open_project(&project_dir).unwrap();
    let root = &reopened.snapshot().scene_nodes[0];

    assert!(project_dir
        .join("assets/scripts/PlayerController.cs")
        .exists());
    assert!(root.scripts.contains_key("PlayerController"));
    assert!(reopened
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/scripts/PlayerController.cs"));
}

#[test]
fn project_asset_register_refresh_open_workflow() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir).unwrap();
    let asset_path = project_dir.join("assets/custom/player.prefab");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "prefab").unwrap();

    assert!(service
        .register_asset("assets/custom/player.prefab")
        .is_success());
    service.refresh_assets();
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.prefab")
        .unwrap()
        .id
        .clone();

    service.select_asset(&asset_id);
    service.open_selected_asset();

    assert!(service.snapshot().console_entries.iter().any(|entry| {
        entry.source == "assets"
            && entry.message == "Selected asset path: assets/custom/player.prefab"
    }));

    let (reopened, _) = EditorService::open_project(&project_dir).unwrap();
    assert!(reopened
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/player.prefab"));
}

#[test]
fn launcher_job_and_asset_lifecycle_workflow() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let recents = temp.path().join("recents.toml");
    let launcher = LauncherService::with_recents_path(&recents);

    let created = launcher.create_project(&project_dir).unwrap();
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

#[test]
fn host_route_asset_job_undo_workflow() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let recents = temp.path().join("recents.toml");
    let launcher = LauncherService::with_recents_path(&recents);
    let mut host = EditorHost::with_parts(EditorService::new(), launcher);

    let created = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.CreateProject")
            .with_argument("path", project_dir.display().to_string().into()),
    );
    assert!(created.is_success());
    assert_eq!(host.service().snapshot().project_name, "sample-project");

    let asset_path = project_dir.join("assets/custom/host.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "host").unwrap();

    let enqueued = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Service.Jobs.EnqueueImportAsset")
            .with_argument("path", "assets/custom/host.txt".into())
            .with_argument("label", "Import host asset".into()),
    );
    let Some(job_id) = enqueued.value.and_then(|value| value.as_u64()) else {
        panic!("expected import job id");
    };
    let ran = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Service.Jobs.Run")
            .with_argument("id", job_id.into()),
    );
    assert!(ran.is_success());

    let asset = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.GetAssetAtPath")
            .with_argument("path", "assets/custom/host.txt".into()),
    );
    let asset_id = string_object_field(asset.value.as_ref().unwrap(), "id").to_string();
    assert_eq!(
        string_object_field(asset.value.as_ref().unwrap(), "lifecycleState"),
        AssetLifecycleState::Imported.label()
    );

    let renamed = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Assets.EditorAssets.Rename")
            .with_argument("id", asset_id.into())
            .with_argument("newName", "renamed.txt".into()),
    );
    assert!(renamed.is_success());
    assert!(project_dir.join("assets/custom/renamed.txt").exists());

    let undone = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Undo.EditorUndo.Undo",
    ));
    assert!(undone.is_success());
    assert!(project_dir.join("assets/custom/host.txt").exists());
}

fn string_object_field<'a>(value: &'a EditorHostValue, name: &str) -> &'a str {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object");
    };
    fields
        .get(name)
        .and_then(EditorHostValue::as_str)
        .expect("expected string field")
}
