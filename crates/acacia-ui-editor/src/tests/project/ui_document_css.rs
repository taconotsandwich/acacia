use super::*;
#[test]
fn create_ui_document_writes_stable_element_ids() {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();

    let (_, path) = create_ui_document_asset(&service, &mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    let markup = std::fs::read_to_string(&file).unwrap();

    assert_eq!(path, "assets/ui/hud.html");
    assert!(markup.contains("<!DOCTYPE html><html>"));
    assert!(markup.contains("<body>"));
    assert!(markup.contains("acacia-id=\"panel-root\""));
    assert!(markup.contains("acacia-id=\"button\""));
    let asset = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .cloned()
        .expect("created UI document should be registered");
    assert_eq!(asset.kind, "acacia.node.nodeasset");
}

#[test]
fn edit_ui_document_stylesheet_field_journaled_rewrites_linked_css() {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();

    let (_, path) = create_ui_document_asset(&service, &mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    let css_file = file.parent().unwrap().join("theme.css");
    std::fs::write(&css_file, ".panel {\n  color: white;\n}\n").unwrap();
    let markup = std::fs::read_to_string(&file)
        .unwrap()
        .replace("<head>", "<head>\n    <link rel=\"stylesheet\" href=\"theme.css\" />");
    std::fs::write(&file, markup).unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();

    let operation =
        edit_ui_document_stylesheet_field_journaled(&service, &mut state, &asset_id, "theme.css", "decl:0:0", "#fff")
            .unwrap();

    assert!(operation.has_effect());
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: #fff;\n}\n"
    );

    operation.undo(&service).unwrap();
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: white;\n}\n"
    );

    operation.redo(&service).unwrap();
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: #fff;\n}\n"
    );
}

#[test]
fn edit_css_stylesheet_field_journaled_rewrites_css_asset() {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();
    let css_file = temp.path().join("assets/ui/theme.css");
    std::fs::create_dir_all(css_file.parent().unwrap()).unwrap();
    std::fs::write(&css_file, ".panel {\n  color: white;\n}\n").unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/ui/theme.css")
        .expect("CSS asset should be imported")
        .id
        .clone();

    let operation = edit_css_stylesheet_field_journaled(&service, &mut state, &asset_id, "decl:0:0", "#fff").unwrap();

    assert!(operation.has_effect());
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: #fff;\n}\n"
    );

    operation.undo(&service).unwrap();
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: white;\n}\n"
    );

    operation.redo(&service).unwrap();
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".panel {\n  color: #fff;\n}\n"
    );
}

#[test]
fn set_ui_document_style_property_journaled_rewrites_embedded_css() {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();

    let (_, path) = create_ui_document_asset(&service, &mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    refresh_project_assets(&service, &mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();

    let operation =
        set_ui_document_style_property_journaled(&service, &mut state, &asset_id, "panel-root", "padding", "16px")
            .unwrap();

    assert!(operation.has_effect());
    let markup = std::fs::read_to_string(&file).unwrap();
    assert!(markup.contains("#panel-root { padding: 16px; }"));
    assert!(markup.contains("<style>"));

    operation.undo(&service).unwrap();
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("#panel-root { padding: 12px; }")
    );
}

#[test]
fn set_ui_document_style_property_journaled_adds_missing_property_to_linked_css() {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();

    let (_, path) = create_ui_document_asset(&service, &mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    let css_file = file.parent().unwrap().join("theme.css");
    std::fs::write(&css_file, ".root {\n  color: white;\n}\n").unwrap();
    let markup = std::fs::read_to_string(&file).unwrap().replace(
        "</head>",
        "    <link rel=\"stylesheet\" href=\"theme.css\" />\n  </head>",
    );
    std::fs::write(&file, markup).unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();

    let operation =
        set_ui_document_style_property_journaled(&service, &mut state, &asset_id, "button", "width", "144px").unwrap();

    assert!(operation.has_effect());
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".root {\n  color: white;\n}\n\n#button {\n  width: 144px;\n}\n"
    );

    operation.undo(&service).unwrap();
    assert_eq!(
        std::fs::read_to_string(&css_file).unwrap(),
        ".root {\n  color: white;\n}\n"
    );
}

#[test]
fn edit_ui_document_stylesheet_field_journaled_rejects_non_css_href() {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();

    let (_, path) = create_ui_document_asset(&service, &mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    let style_file = file.parent().unwrap().join("theme.style");
    std::fs::write(&style_file, ".panel {\n  color: white;\n}\n").unwrap();
    let markup = std::fs::read_to_string(&file)
        .unwrap()
        .replace("<head>", "<head>\n    <link rel=\"stylesheet\" href=\"theme.style\" />");
    std::fs::write(&file, markup).unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();

    let error =
        edit_ui_document_stylesheet_field_journaled(&service, &mut state, &asset_id, "theme.style", "decl:0:0", "#fff")
            .unwrap_err();

    assert!(matches!(error, UIAuthoringError::InvalidUIStylesheetHref { .. }));
}

#[test]
fn set_ui_document_style_properties_journaled_batches_embedded_and_inline_with_undo_redo() {
    let temp = tempfile::tempdir().unwrap();
    write_ui_test_project_manifest(temp.path());
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    let service = project_import_service_for_project(temp.path()).unwrap();

    let (_, path) = create_ui_document_asset(&service, &mut state, "hud").unwrap();
    let file = temp.path().join(&path);
    let initial_markup = std::fs::read_to_string(&file)
        .unwrap()
        .replace("</div>", "  <label acacia-id=\"hint\">Hint</label>\n    </div>");
    std::fs::write(&file, &initial_markup).unwrap();
    refresh_project_assets(&service, &mut state).unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();

    // Update multiple CSS declarations on an element with an `id` (`#button`) in one operation.
    let op_button = set_ui_document_style_properties_journaled(
        &service,
        &mut state,
        &asset_id,
        "button",
        &[("position", "relative"), ("left", "40px"), ("top", "24px")],
        "Move UI element",
    )
    .unwrap();
    assert!(op_button.has_effect());
    let after_button = std::fs::read_to_string(&file).unwrap();
    assert!(after_button.contains("#button {"));
    assert!(after_button.contains("position: relative;"));
    assert!(after_button.contains("left: 40px;"));
    assert!(after_button.contains("top: 24px;"));

    op_button.undo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), initial_markup);
    op_button.redo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), after_button);
    op_button.undo(&service).unwrap();

    // Element lacking HTML `id` falls back cleanly to inline `style="..."` in one journaled op.
    let op_hint = set_ui_document_style_properties_journaled(
        &service,
        &mut state,
        &asset_id,
        "hint",
        &[("width", "180px"), ("height", "48px")],
        "Resize UI element",
    )
    .unwrap();
    assert!(op_hint.has_effect());
    let after_hint = std::fs::read_to_string(&file).unwrap();
    assert!(after_hint.contains("acacia-id=\"hint\""));
    assert!(after_hint.contains("width: 180px"));
    assert!(after_hint.contains("height: 48px"));

    op_hint.undo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), initial_markup);
}
