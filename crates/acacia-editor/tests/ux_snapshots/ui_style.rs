use super::*;

#[test]
fn ui_document_style_route_validation_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("ux-ui-document-game");
    let mut host = test_host(temp.path());
    create_project(&mut host, &project_dir);
    enable_ui_package(&mut host);

    let document_path = dispatch_string(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    let document_file = project_dir.join(&document_path);
    let stylesheet_file = document_file.parent().unwrap().join("theme.css");
    std::fs::write(
        &stylesheet_file,
        "#panel-root {\n  padding: 10px;\n  color: white;\n}\n",
    )
    .unwrap();
    let markup = std::fs::read_to_string(&document_file).unwrap().replace(
        "<head>",
        "<head>\n<link rel=\"stylesheet\" href=\"theme.css\" />",
    );
    std::fs::write(&document_file, markup).unwrap();
    dispatch_ok(&mut host, refresh_scan_only_request());
    let asset_id = asset_id_for_path(&host, &document_path);

    let stylesheet_edit = dispatch_json(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStylesheetField")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("href", "theme.css".into())
            .with_argument("field", "decl:0:1".into())
            .with_argument("value", "#fff".into()),
    );
    assert!(
        stylesheet_edit["error"].is_null(),
        "linked stylesheet edit failed: {stylesheet_edit:?}"
    );
    let style_property_edit = dispatch_json(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStyleProperty")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("element", "panel-root".into())
            .with_argument("property", "padding".into())
            .with_argument("value", "20px".into()),
    );
    assert!(
        style_property_edit["error"].is_null(),
        "style property edit failed: {style_property_edit:?}"
    );

    let css_after_edits = std::fs::read_to_string(&stylesheet_file).unwrap();
    let undo_label = dispatch_json(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.Undo.EditorUndo.NextUndoLabel"),
    );
    let undo = dispatch_json(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.Undo.EditorUndo.Undo"),
    );
    assert!(undo["error"].is_null(), "undo failed: {undo:?}");
    let css_after_undo = std::fs::read_to_string(&stylesheet_file).unwrap();
    let redo = dispatch_json(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.Undo.EditorUndo.Redo"),
    );
    assert!(redo["error"].is_null(), "redo failed: {redo:?}");
    let css_after_redo = std::fs::read_to_string(&stylesheet_file).unwrap();

    let invalid_requests = json!([
        {
            "case": "non-local stylesheet href",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStylesheetField")
                    .with_argument("asset", asset_id.clone().into())
                    .with_argument("href", "https://example.test/theme.css".into())
                    .with_argument("field", "decl:0:0".into())
                    .with_argument("value", "red".into()),
            ),
        },
        {
            "case": "unsupported stylesheet field",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStylesheetField")
                    .with_argument("asset", asset_id.clone().into())
                    .with_argument("href", "theme.css".into())
                    .with_argument("field", "unknown:0".into())
                    .with_argument("value", "red".into()),
            ),
        },
        {
            "case": "missing style element",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStyleProperty")
                    .with_argument("asset", asset_id.clone().into())
                    .with_argument("element", "missing-panel".into())
                    .with_argument("property", "padding".into())
                    .with_argument("value", "12px".into()),
            ),
        },
        {
            "case": "invalid property name",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStyleProperty")
                    .with_argument("asset", asset_id.clone().into())
                    .with_argument("element", "panel-root".into())
                    .with_argument("property", "-bad".into())
                    .with_argument("value", "red".into()),
            ),
        },
    ]);

    let snapshot = json!({
        "createdUiDocument": document_path,
        "describedRoutes": [
            dispatch_json(
                &mut host,
                EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
                    .with_argument("route", "Acacia.Editor.UI.UIDocuments.SetStylesheetField".into()),
            ),
            dispatch_json(
                &mut host,
                EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
                    .with_argument("route", "Acacia.Editor.UI.UIDocuments.SetStyleProperty".into()),
            ),
        ],
        "successfulEdits": {
            "stylesheet": stylesheet_edit,
            "styleProperty": style_property_edit,
            "cssAfterEdits": css_after_edits,
        },
        "undoRedo": {
            "nextUndoLabel": undo_label,
            "undo": undo,
            "cssAfterUndo": css_after_undo,
            "redo": redo,
            "cssAfterRedo": css_after_redo,
        },
        "invalidRequests": invalid_requests,
    });

    assert_ux_snapshot(
        "ui_document_style_route_validation_snapshot",
        normalize_snapshot(snapshot, Some(&project_dir)),
    );
}
