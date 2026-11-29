use super::*;

#[test]
fn a_subasset_opens_the_source_file_that_contains_it() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("assets/model.glb");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"model source").unwrap();
    for asset in ["assets/model.glb", "assets/model.glb#mesh/Cube"] {
        let source = asset_source_path(temp.path(), asset);
        assert_eq!(std::fs::read(&source).unwrap(), b"model source");
        assert_eq!(source, file);
    }
}

#[test]
fn save_selection_rejects_a_replacement_world_without_writing_it() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let (mut session, _) = EditorSession::create_project(&root, None).unwrap();
    let selection = FileSelection::save_world(&session).unwrap();
    session.new_world(Some("assets/worlds/replacement.acacia".into()));
    let destination = root.join("assets/worlds/wrong.acacia");
    assert!(
        selection
            .finish(&mut session, &destination)
            .error_kind
            .is_some()
    );
    assert!(!destination.exists());
    assert_eq!(
        session.world_document_path(),
        Some("assets/worlds/replacement.acacia")
    );
}

#[test]
fn saving_the_captured_world_updates_its_document_path() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let (mut session, _) = EditorSession::create_project(&root, None).unwrap();
    let selection = FileSelection::save_world(&session).unwrap();
    let destination = root.join("assets/worlds/renamed.acacia");
    let result = selection.finish(&mut session, &destination);
    assert!(result.is_success(), "{result:?}");
    assert!(destination.is_file());
    assert_eq!(
        session.world_document_path(),
        Some("assets/worlds/renamed.acacia")
    );
}
