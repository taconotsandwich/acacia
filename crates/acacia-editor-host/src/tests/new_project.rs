use super::*;

#[test]
fn draft_cancel_and_reopen_discard_old_values_and_errors() {
    let mut draft = NewProjectDraft::default();
    draft.begin(Some(Path::new("/projects/current")), PathBuf::from("/fallback"));
    assert_eq!(draft.location, "/projects");
    draft.edit("name", "draft");
    draft.error = "invalid".into();
    draft.edit("name", "corrected");
    assert!(draft.error.is_empty());
    draft.cancel();
    draft.edit("name", "late native callback");
    assert_eq!(draft, NewProjectDraft::default());
    draft.begin(None, PathBuf::from("/fallback"));
    assert_eq!(draft.location, "/fallback");
    assert!(draft.open && draft.name.is_empty());
}

#[test]
fn target_path_joins_the_trimmed_name_onto_the_location() {
    let mut draft = NewProjectDraft::default();
    draft.begin(None, PathBuf::from("/projects"));
    assert_eq!(draft.target_path(), "/projects", "no name yet");
    draft.edit("name", "  arena ");
    assert_eq!(
        Path::new(&draft.target_path()),
        Path::new("/projects").join("arena")
    );
    draft.edit("location", " relative ");
    assert_eq!(
        Path::new(&draft.target_path()),
        std::env::current_dir().unwrap().join("relative").join("arena")
    );
    draft.edit("location", "  ");
    assert_eq!(draft.target_path(), "", "no location");
}

#[test]
fn templates_carry_a_description_and_an_icon_in_catalog_order() {
    let templates = acacia_project::scaffold::bundled_template_presets()
        .unwrap()
        .into_iter()
        .map(NewProjectTemplate::from)
        .collect::<Vec<_>>();
    let ids = templates
        .iter()
        .map(|template| template.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        [
            "sample-3d-minimal",
            "sample-2d-minimal",
            "sample-core",
            "sample-rust-minimal",
            "sample-nostd-minimal"
        ]
    );
    assert_eq!(templates[0].label, "3D Minimal");
    assert_eq!(templates[0].icon, "cube");
    assert!(
        templates
            .iter()
            .all(|t| !t.description.is_empty() && !t.icon.is_empty())
    );
}

fn temp_dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn rejects_empty_name() {
    let parent = temp_dir();
    let err = validate_new_project("   ", &parent.path().display().to_string()).unwrap_err();
    assert!(err.contains("project name"), "got: {err}");
}

#[test]
fn rejects_all_symbol_name() {
    let parent = temp_dir();
    let err = validate_new_project("___", &parent.path().display().to_string()).unwrap_err();
    assert!(err.contains("lowercase letters"), "got: {err}");
}

#[test]
fn rejects_illegal_characters() {
    let parent = temp_dir();
    let parent_str = parent.path().display().to_string();
    for bad in ['/', '\\', ':', '*', '?', '"', '<', '>', '|'] {
        let name = format!("game{bad}name");
        let err = validate_new_project(&name, &parent_str).unwrap_err();
        assert!(err.contains("lowercase letters"), "char {bad:?} -> {err}");
    }
}

#[test]
fn rejects_missing_parent() {
    let parent = temp_dir();
    let missing = parent.path().join("does-not-exist");
    let err = validate_new_project("my-game", &missing.display().to_string()).unwrap_err();
    assert!(err.contains("does not exist"), "got: {err}");
}

#[test]
fn rejects_parent_that_is_a_file() {
    let parent = temp_dir();
    let file = parent.path().join("a-file.txt");
    std::fs::write(&file, "x").unwrap();
    let err = validate_new_project("my-game", &file.display().to_string()).unwrap_err();
    assert!(err.contains("not a folder"), "got: {err}");
}

#[test]
fn rejects_existing_target_dir() {
    let parent = temp_dir();
    std::fs::create_dir(parent.path().join("my-game")).unwrap();
    let err = validate_new_project("my-game", &parent.path().display().to_string()).unwrap_err();
    assert!(err.contains("already exists"), "got: {err}");
}

#[test]
fn accepts_valid_request_and_trims_name() {
    let parent = temp_dir();
    let validated = validate_new_project("  my-game  ", &parent.path().display().to_string()).unwrap();
    assert_eq!(validated.name, "my-game");
    assert_eq!(validated.project_dir, parent.path().join("my-game"));
}
