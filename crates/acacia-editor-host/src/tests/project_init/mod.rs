use super::*;

#[test]
fn recovery_session_has_authoring_metadata_without_an_open_project() {
    let (_, session) = empty_editor().unwrap();
    let snapshot = session.snapshot();
    assert!(snapshot.project_path.is_empty());
    assert!(snapshot.component_manifest_available);
    assert!(!snapshot.component_descriptors.is_empty());
}

#[test]
fn missing_project_returns_an_actionable_open_error() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("missing");
    let error = match open_project(&missing) {
        Ok(_) => panic!("missing project must fail to open"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("could not open editor project"));
    assert!(error.contains(missing.to_str().unwrap()));
}
