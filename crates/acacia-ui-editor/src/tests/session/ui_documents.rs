use super::*;
use acacia_editor::presentation::asset_structure::AssetStructurePanel;

#[test]
fn ui_creation_selection_and_drag_identity_are_session_owned() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("ui-authoring");
    let (mut session, _) = EditorSession::create_project(&root, None).unwrap();
    let manifest_path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&root)).unwrap();
    let mut manifest = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap()
        .push("acacia-ui");
    std::fs::write(manifest_path, manifest.to_string()).unwrap();
    session.reload_packages().unwrap();
    let (result, path) = session.create_ui_document("Panel");
    assert!(result.is_success(), "{result:?}");
    let path = path.unwrap();
    let asset = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    session.select_asset(&asset);
    let (result, inserted) = session.insert_ui_document_template(&asset, "", "panel");
    assert!(result.is_success(), "{result:?}");
    let inserted = inserted.unwrap();
    assert_eq!(session.presentation().structure_selection.element_id, inserted);
    assert_eq!(
        session.presentation().inspector.asset_detail.selection.element_id,
        inserted
    );
    let before_duplicate = std::fs::read(root.join(&path)).unwrap();
    assert!(session.begin_asset_structure_drag(&inserted));
    let (result, duplicate) = session.duplicate_ui_element(&asset, &inserted);
    assert!(result.is_success(), "{result:?}");
    let duplicate = duplicate.unwrap();
    assert_ne!(inserted, duplicate);
    assert_eq!(session.presentation().structure_selection.element_id, duplicate);
    let after_duplicate = std::fs::read(root.join(&path)).unwrap();
    assert!(
        !session
            .finish_asset_structure_drag(0, DropPosition::Inside)
            .is_success()
    );
    assert_eq!(std::fs::read(root.join(&path)).unwrap(), after_duplicate);
    session.undo();
    assert_eq!(std::fs::read(root.join(&path)).unwrap(), before_duplicate);
    session.redo();
    assert_eq!(std::fs::read(root.join(&path)).unwrap(), after_duplicate);
    assert!(session.begin_asset_structure_drag(&duplicate));
    let panel = AssetStructurePanel::from_snapshot(&session.snapshot());
    let target = panel.rows.iter().position(|row| row.id == inserted).unwrap() as i32;
    let moved = session.finish_asset_structure_drag(target, DropPosition::Inside);
    assert!(moved.is_success(), "{moved:?}");
    let panel = AssetStructurePanel::from_snapshot(&session.snapshot());
    let parent_depth = panel.rows.iter().find(|row| row.id == inserted).unwrap().depth;
    assert_eq!(
        panel.rows.iter().find(|row| row.id == duplicate).unwrap().depth,
        parent_depth + 1
    );
    session.undo();
    assert_eq!(std::fs::read(root.join(&path)).unwrap(), after_duplicate);

    session.presentation_mut().select_asset_element(&asset, &inserted);
    session.begin_asset_element_rename();
    session.presentation_mut().select_asset_element(&asset, &duplicate);
    assert!(
        session
            .finish_asset_element_rename(&asset, &inserted, "captured-target")
            .is_success()
    );
    session.presentation_mut().select_asset_element(&asset, &inserted);
    assert_eq!(
        AssetStructurePanel::from_snapshot(&session.snapshot()).selected_html_id,
        "captured-target"
    );
    session.presentation_mut().select_asset_element(&asset, &duplicate);
    assert_ne!(
        AssetStructurePanel::from_snapshot(&session.snapshot()).selected_html_id,
        "captured-target"
    );
    session.undo();
    assert_eq!(std::fs::read(root.join(&path)).unwrap(), after_duplicate);
}

#[test]
fn creating_a_ui_document_is_one_undo_step() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("ui-authoring");
    let (mut session, _) = EditorSession::create_project(&root, None).unwrap();
    let manifest_path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&root)).unwrap();
    let mut manifest = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap()
        .push("acacia-ui");
    std::fs::write(manifest_path, manifest.to_string()).unwrap();
    session.reload_packages().unwrap();
    let document = acacia_editor::session::AssetCreation::Template {
        kind: "ui-document",
        template: "",
    };
    acacia_editor::session::fixture::assert_creation_is_one_undo_step(&mut session, |session| {
        session.create_and_select_asset(document)
    });
}
