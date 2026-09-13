use super::*;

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
    let validated =
        validate_new_project("  my-game  ", &parent.path().display().to_string()).unwrap();
    assert_eq!(validated.name, "my-game");
    assert_eq!(validated.project_dir, parent.path().join("my-game"));
}
