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
fn target_path_joins_the_trimmed_name_onto_the_absolute_location() {
    let parent = std::env::current_dir().unwrap();
    let mut draft = NewProjectDraft::default();
    draft.begin(None, parent.clone());
    assert_eq!(Path::new(&draft.target_path()), parent, "no name yet");
    draft.edit("name", "  arena ");
    assert_eq!(Path::new(&draft.target_path()), parent.join("arena"));
    draft.edit("location", " relative ");
    assert_eq!(Path::new(&draft.target_path()), parent.join("relative").join("arena"));
    draft.edit("location", "  ");
    assert_eq!(draft.target_path(), "", "no location");
}

#[test]
fn a_template_keeps_its_presets_label_description_and_icon() {
    let template = NewProjectTemplate::from(acacia_project::scaffold::TemplatePreset {
        id: "sample-2d-minimal".into(),
        label: "2D Minimal".into(),
        description: "A 2D world with a camera".into(),
        icon: "squares-2x2".into(),
    });
    assert_eq!(
        template,
        NewProjectTemplate {
            id: "sample-2d-minimal".into(),
            label: "2D Minimal".into(),
            description: "A 2D world with a camera".into(),
            icon: "squares-2x2".into(),
        }
    );
}

fn temp_dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn rejects_empty_name() {
    let parent = temp_dir();
    let err = validate_new_project("   ", &parent.path().display().to_string()).unwrap_err();
    assert_eq!(err, NewProjectValidationError::EmptyName);
    assert!(err.to_string().contains("project name"), "got: {err}");
}

#[test]
fn rejects_all_symbol_name() {
    let parent = temp_dir();
    let err = validate_new_project("___", &parent.path().display().to_string()).unwrap_err();
    assert!(matches!(err, NewProjectValidationError::InvalidName(_)), "got: {err}");
    assert!(err.to_string().contains("lowercase letters"), "got: {err}");
}

#[test]
fn rejects_illegal_characters() {
    let parent = temp_dir();
    let parent_str = parent.path().display().to_string();
    for bad in ['/', '\\', ':', '*', '?', '"', '<', '>', '|'] {
        let name = format!("game{bad}name");
        let err = validate_new_project(&name, &parent_str).unwrap_err();
        assert!(
            matches!(err, NewProjectValidationError::InvalidName(_)),
            "char {bad:?} -> {err}"
        );
        assert!(err.to_string().contains("lowercase letters"), "char {bad:?} -> {err}");
    }
}

#[test]
fn rejects_missing_parent() {
    let parent = temp_dir();
    let missing = parent.path().join("does-not-exist");
    let err = validate_new_project("my-game", &missing.display().to_string()).unwrap_err();
    assert!(
        matches!(err, NewProjectValidationError::LocationNotFound { .. }),
        "got: {err}"
    );
    assert!(err.to_string().contains("does not exist"), "got: {err}");
}

#[test]
fn rejects_parent_that_is_a_file() {
    let parent = temp_dir();
    let file = parent.path().join("a-file.txt");
    std::fs::write(&file, "x").unwrap();
    let err = validate_new_project("my-game", &file.display().to_string()).unwrap_err();
    assert!(
        matches!(err, NewProjectValidationError::LocationNotDirectory { .. }),
        "got: {err}"
    );
    assert!(err.to_string().contains("not a folder"), "got: {err}");
}

#[test]
fn rejects_existing_target_dir() {
    let parent = temp_dir();
    std::fs::create_dir(parent.path().join("my-game")).unwrap();
    let err = validate_new_project("my-game", &parent.path().display().to_string()).unwrap_err();
    assert!(
        matches!(err, NewProjectValidationError::AlreadyExists { ref name } if name == "my-game"),
        "got: {err}"
    );
    assert!(err.to_string().contains("already exists"), "got: {err}");
}

#[test]
fn accepts_valid_request_and_trims_name() {
    let parent = temp_dir();
    let validated = validate_new_project("  my-game  ", &parent.path().display().to_string()).unwrap();
    assert_eq!(validated.name, "my-game");
    assert_eq!(validated.project_dir, parent.path().join("my-game"));
}
