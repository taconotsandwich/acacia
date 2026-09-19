use super::*;

#[test]
fn save_selection_rejects_a_replacement_world_without_writing_it() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let (mut session, _) = EditorSession::create_project(&root, None).unwrap();
    let selection = FileSelection::save_world(&session).unwrap();
    session.new_world(Some("assets/worlds/replacement.acacia".into()));
    let destination = root.join("assets/worlds/wrong.acacia");
    assert!(selection
        .finish(&mut session, &destination)
        .error_kind
        .is_some());
    assert!(!destination.exists());
    assert_eq!(
        session.world_document_path(),
        Some("assets/worlds/replacement.acacia")
    );
}

#[test]
fn saving_the_captured_world_updates_its_document_path() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let (mut session, _) = EditorSession::create_project(&root, None).unwrap();
    let selection = FileSelection::save_world(&session).unwrap();
    let destination = root.join("assets/worlds/renamed.acacia");
    assert!(selection.finish(&mut session, &destination).is_success());
    assert!(destination.is_file());
    assert_eq!(
        session.world_document_path(),
        Some("assets/worlds/renamed.acacia")
    );
}
