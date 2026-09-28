use super::*;

#[test]
fn launcher_service_opens_and_records_project() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    let recents = temp.path().join("recents.toml");
    acacia_project::scaffold::create_project(
        &project,
        "project",
        acacia_project::scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    let service = LauncherService::with_recents_path(&recents);

    let result = service.open_project(project.join("acacia.toml")).unwrap();

    assert_eq!(result.action, LauncherProjectAction::Opened);
    assert_eq!(result.project.unwrap().name, "project");
    assert_eq!(result.recent_projects.len(), 1);
    assert_eq!(
        result.recent_projects[0].path,
        project.canonicalize().unwrap().display().to_string()
    );
}

#[test]
fn launcher_service_creates_and_registers_projects() {
    let temp = tempfile::tempdir().unwrap();
    let created_project = temp.path().join("created");
    let existing_project = temp.path().join("existing");
    let recents = temp.path().join("recents.toml");
    acacia_project::scaffold::create_project(
        &existing_project,
        "existing",
        acacia_project::scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    let service = LauncherService::with_recents_path(&recents);

    let created = service.create_project(&created_project, None).unwrap();
    let registered = service
        .register_existing_project(&existing_project)
        .unwrap();

    assert_eq!(created.action, LauncherProjectAction::Created);
    assert_eq!(registered.action, LauncherProjectAction::Registered);
    assert_eq!(registered.recent_projects.len(), 2);
    assert_eq!(registered.recent_projects[0].name, "existing");
    assert_eq!(registered.recent_projects[1].name, "created");
}

#[test]
fn launcher_service_create_project_threads_template() {
    let temp = tempfile::tempdir().unwrap();
    let default_project = temp.path().join("default-game");
    let two_d_project = temp.path().join("two-d-game");
    let recents = temp.path().join("recents.toml");
    let service = LauncherService::with_recents_path(&recents);

    let default_result = service.create_project(&default_project, None).unwrap();
    let two_d_result = service
        .create_project(&two_d_project, Some("sample-2d-minimal".to_string()))
        .unwrap();

    // Both creations are recorded in recents (most-recent first).
    assert_eq!(default_result.action, LauncherProjectAction::Created);
    assert_eq!(two_d_result.action, LauncherProjectAction::Created);
    assert_eq!(two_d_result.recent_projects.len(), 2);
    assert_eq!(two_d_result.recent_projects[0].name, "two-d-game");
    assert_eq!(two_d_result.recent_projects[1].name, "default-game");

    let default_world =
        std::fs::read_to_string(default_project.join("assets/worlds/main.acacia")).unwrap();
    let two_d_world =
        std::fs::read_to_string(two_d_project.join("assets/worlds/main.acacia")).unwrap();
    assert!(default_world.contains("dimension = \"3d\""));
    assert!(two_d_world.contains("dimension = \"2d\""));
    assert!(!default_project
        .join("assets/scripts/csharp/DefaultGame.csproj")
        .exists());
    assert!(!two_d_project
        .join("assets/scripts/csharp/TwoDGame.csproj")
        .exists());
}

#[test]
fn launcher_service_removes_clears_and_prunes_recents() {
    let temp = tempfile::tempdir().unwrap();
    let valid_project = temp.path().join("valid");
    let removed_project = temp.path().join("removed");
    let recents = temp.path().join("recents.toml");
    acacia_project::scaffold::create_project(
        &valid_project,
        "valid",
        acacia_project::scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    acacia_project::scaffold::create_project(
        &removed_project,
        "removed",
        acacia_project::scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    let service = LauncherService::with_recents_path(&recents);
    service.register_existing_project(&valid_project).unwrap();
    service.register_existing_project(&removed_project).unwrap();

    let removed = service
        .remove_recent_project(removed_project.join("."))
        .unwrap();
    assert_eq!(removed.action, LauncherProjectAction::Removed);
    assert_eq!(removed.recent_projects.len(), 1);
    assert_eq!(removed.recent_projects[0].name, "valid");

    std::fs::remove_file(valid_project.join("acacia.toml")).unwrap();
    let pruned = service.prune_unavailable_recent_projects().unwrap();
    assert_eq!(pruned.action, LauncherProjectAction::Pruned);
    assert!(pruned.recent_projects.is_empty());

    service.register_existing_project(&removed_project).unwrap();
    let cleared = service.clear_recent_projects().unwrap();
    assert_eq!(cleared.action, LauncherProjectAction::Cleared);
    assert!(cleared.recent_projects.is_empty());
    assert!(service.recent_projects().is_empty());
}
