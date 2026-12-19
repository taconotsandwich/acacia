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
    assert!(selection.finish(&mut session, &destination).error_kind.is_some());
    assert!(!destination.exists());
    assert_eq!(session.world_document_path(), Some("assets/worlds/replacement.acacia"));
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
    assert_eq!(session.world_document_path(), Some("assets/worlds/renamed.acacia"));
}

#[test]
fn moving_a_selected_asset_relocates_it_and_updates_its_path() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap().join("project");
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::write(
        root.join("acacia.toml"),
        "[project]\nname = \"file-selection\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let (mut session, _) = EditorSession::open_project(&root, None).unwrap();
    let source = root.join("assets/notes.txt");
    std::fs::write(&source, b"hello").unwrap();
    let imported = FileSelection::import(&session)
        .expect("project open for import")
        .finish(&mut session, &source);
    assert!(imported.is_success(), "{imported:?}");
    let asset = session
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == "assets/notes.txt")
        .expect("imported asset in snapshot");
    assert!(FileSelection::move_asset(&session).is_none());

    assert!(session.select_asset(&asset.id).is_success());
    let selection = FileSelection::move_asset(&session).expect("move selection for selected asset");
    assert_eq!(selection.directory, root);
    assert_eq!(selection.filename, asset.name);

    let destination = root.join("assets/moved-notes.txt");
    let result = selection.finish(&mut session, &destination);
    assert!(result.is_success(), "{result:?}");
    assert!(!source.exists());
    assert!(destination.is_file());
    assert!(
        session
            .snapshot()
            .assets
            .iter()
            .any(|entry| entry.id == asset.id && entry.path == "assets/moved-notes.txt")
    );
}
