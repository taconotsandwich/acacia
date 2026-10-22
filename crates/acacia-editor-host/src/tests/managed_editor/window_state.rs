use super::*;

#[test]
fn state_location_uses_only_the_injected_project_paths_and_identity() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("project");
    std::fs::create_dir(&project).unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(directory.path().join("user"));
    let location = EditorWindowStateLocation::for_project(&paths, &project).unwrap();
    assert_eq!(
        std::path::Path::new(&location.file),
        paths
            .project_state_dir(&project)
            .join("editor/window-state.bin")
    );
    assert_eq!(
        location.project_identity,
        acacia_paths::project_path_key(&project)
    );
    assert!(!std::path::Path::new(&location.file).exists());
    let json = serde_json::to_value(&location).unwrap();
    assert_eq!(json["projectIdentity"], location.project_identity);
    assert_eq!(json["file"], location.file);
}

#[test]
fn relative_storage_roots_are_refused_instead_of_using_a_default_path() {
    let paths = acacia_paths::AcaciaPaths::from_root("relative");
    assert!(
        EditorWindowStateLocation::for_project(&paths, std::path::Path::new("project")).is_err()
    );
}
