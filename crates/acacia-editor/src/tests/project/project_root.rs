/// Reach `target` without ever forming an absolute path: one `..` per
/// component of the current directory walks up to the filesystem root, and the
/// target's own components are appended from there. The test binary runs with
/// an arbitrary current directory and shares it with every other test in the
/// suite, so this reads it and never sets it.
fn relative_path_to(target: &Path) -> PathBuf {
    let current = std::env::current_dir().expect("current directory");
    let mut relative = PathBuf::new();
    for component in current.components() {
        if matches!(component, std::path::Component::Normal(_)) {
            relative.push("..");
        }
    }
    for component in target.components() {
        if let std::path::Component::Normal(name) = component {
            relative.push(name);
        }
    }
    relative
}

#[test]
fn open_through_relative_path_resolves_an_absolute_project_dir() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/relative.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "relative").unwrap();

    let relative_project_dir = relative_path_to(&project_dir);
    assert!(relative_project_dir.is_relative());
    let mut reopened = EditorState::default();
    let (info, service) = open_project_into_state(&mut reopened, &relative_project_dir, None).unwrap();

    // The reported symptom: the editor derives import source paths by joining
    // the project directory, and the importer rejects anything that is not
    // canonical within its own canonical asset root.
    let asset_id =
        import_project_asset(&service, &mut reopened, "assets/custom/relative.txt", false)
            .expect("import through a relatively-opened project");
    reimport_project_asset(&service, &mut reopened, &asset_id.to_string())
        .expect("reimport through a relatively-opened project");
    assert!(
        info.project_dir.is_absolute(),
        "project opened through `{}` kept a relative directory `{}`",
        relative_project_dir.display(),
        info.project_dir.display()
    );
}

#[test]
fn create_through_relative_path_resolves_an_absolute_project_dir() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let relative_project_dir = relative_path_to(&project_dir);
    assert!(relative_project_dir.is_relative());
    let mut state = EditorState::default();

    let (info, _) = create_project_into_state(&mut state, &relative_project_dir, None).unwrap();

    assert_eq!(info.name, "sample-project");
    assert!(
        info.project_dir.is_absolute(),
        "project created through `{}` kept a relative directory `{}`",
        relative_project_dir.display(),
        info.project_dir.display()
    );
}

#[test]
fn open_rejects_a_project_path_that_does_not_resolve() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();

    let result = open_project_into_state(&mut state, temp.path().join("missing-project"), None);

    assert!(matches!(result, Err(EditorProjectError::InvalidPath(_))));
}

