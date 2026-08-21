use super::*;

#[test]
fn serializes_recent_projects_file() {
    let file = RecentProjectsFile {
        projects: vec![RecentProjectEntry {
            name: "sample".to_string(),
            path: "/tmp/sample".to_string(),
        }],
    };

    let content = toml::to_string(&file).unwrap();
    let parsed: RecentProjectsFile = toml::from_str(&content).unwrap();

    assert_eq!(parsed.projects[0].name, "sample");
    assert_eq!(parsed.projects[0].path, "/tmp/sample");
}

#[test]
fn record_recent_project_persists_canonical_path_and_dedupes() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    std::fs::create_dir(&project).unwrap();
    let recents = temp.path().join("recents.toml");

    record_recent_project_at_path(&recents, "sample", &project).unwrap();
    record_recent_project_at_path(&recents, "sample", &project.join(".")).unwrap();
    let projects = load_recent_projects_from_path(&recents);

    assert_eq!(projects.len(), 1);
    assert_eq!(
        projects[0].path,
        project.canonicalize().unwrap().display().to_string()
    );
}

#[test]
fn record_recent_project_truncates_to_max_entries() {
    let temp = tempfile::tempdir().unwrap();
    let recents = temp.path().join("recents.toml");

    for index in 0..(MAX_RECENTS + 2) {
        let project = temp.path().join(format!("project-{index}"));
        std::fs::create_dir(&project).unwrap();
        record_recent_project_at_path(&recents, &format!("project-{index}"), &project).unwrap();
    }

    let projects = load_recent_projects_from_path(&recents);
    assert_eq!(projects.len(), MAX_RECENTS);
    assert_eq!(projects[0].name, format!("project-{}", MAX_RECENTS + 1));
}

#[test]
fn load_recent_projects_ignores_invalid_config() {
    let temp = tempfile::tempdir().unwrap();
    let recents = temp.path().join("recents.toml");
    std::fs::write(&recents, "not = [valid").unwrap();

    assert!(load_recent_projects_from_path(&recents).is_empty());
}

#[test]
fn remove_recent_project_deletes_matching_canonical_path() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    std::fs::create_dir(&project).unwrap();
    let other = temp.path().join("other");
    std::fs::create_dir(&other).unwrap();
    let recents = temp.path().join("recents.toml");

    record_recent_project_at_path(&recents, "project", &project).unwrap();
    record_recent_project_at_path(&recents, "other", &other).unwrap();

    assert!(remove_recent_project_at_path(&recents, &project.join(".")).unwrap());
    let projects = load_recent_projects_from_path(&recents);

    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].name, "other");
    assert!(!remove_recent_project_at_path(&recents, &project).unwrap());
}

#[test]
fn clear_recent_projects_persists_empty_file() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    std::fs::create_dir(&project).unwrap();
    let recents = temp.path().join("recents.toml");

    record_recent_project_at_path(&recents, "project", &project).unwrap();
    write_recent_projects_to_path(&recents, Vec::new()).unwrap();

    assert!(load_recent_projects_from_path(&recents).is_empty());
}

#[test]
fn validate_recent_project_reports_manifest_status() {
    let temp = tempfile::tempdir().unwrap();
    let valid_project = temp.path().join("valid");
    acacia_project::scaffold::create_project(
        &valid_project,
        "valid",
        acacia_project::scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    let manifest_missing = temp.path().join("manifest-missing");
    std::fs::create_dir(&manifest_missing).unwrap();
    let invalid_manifest = temp.path().join("invalid");
    std::fs::create_dir(&invalid_manifest).unwrap();
    std::fs::write(invalid_manifest.join("acacia.toml"), "bad = [").unwrap();

    assert_eq!(
        validate_recent_project_at_path(&valid_project),
        RecentProjectStatus::Valid
    );
    assert_eq!(
        validate_recent_project_at_path(&manifest_missing),
        RecentProjectStatus::ManifestMissing
    );
    assert_eq!(
        validate_recent_project_at_path(&invalid_manifest),
        RecentProjectStatus::ManifestInvalid
    );
    assert_eq!(
        validate_recent_project_at_path(&temp.path().join("missing")),
        RecentProjectStatus::DirectoryMissing
    );
}

#[test]
fn prune_unavailable_recent_projects_removes_broken_entries() {
    let temp = tempfile::tempdir().unwrap();
    let valid_project = temp.path().join("valid");
    acacia_project::scaffold::create_project(
        &valid_project,
        "valid",
        acacia_project::scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    let broken_project = temp.path().join("broken");
    std::fs::create_dir(&broken_project).unwrap();
    let recents = temp.path().join("recents.toml");
    write_recent_projects_to_path(
        &recents,
        vec![
            RecentProjectEntry {
                name: "valid".to_string(),
                path: valid_project.display().to_string(),
            },
            RecentProjectEntry {
                name: "broken".to_string(),
                path: broken_project.display().to_string(),
            },
            RecentProjectEntry {
                name: "missing".to_string(),
                path: temp.path().join("missing").display().to_string(),
            },
        ],
    )
    .unwrap();

    let projects = prune_unavailable_recent_projects_at_path(&recents).unwrap();

    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].name, "valid");
    assert_eq!(load_recent_projects_from_path(&recents), projects);
}
