use super::*;

#[test]
fn ui_document_structure_authoring_routes_ux_contract_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("ux-ui-document-structure-game");
    let mut host = test_host(temp.path());
    create_project(&mut host, &project_dir);
    enable_ui_package(&mut host);

    let document_path = dispatch_string(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    let asset_id = asset_id_for_path(&host, &document_path);
    let inserted = dispatch_json(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.UI.UIDocuments.InsertElementTemplate")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("parent", "panel-root".into())
            .with_argument("template", "button".into()),
    );
    dispatch_ok(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetElementField")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("element", "button-2".into())
            .with_argument("field", "text".into())
            .with_argument("value", "Open Inventory".into()),
    );
    dispatch_ok(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStyleProperty")
            .with_argument("asset", asset_id.into())
            .with_argument("element", "button-2".into())
            .with_argument("property", "width".into())
            .with_argument("value", "144px".into()),
    );
    let edited_markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();

    let imported_path = "assets/ui/imported.html";
    let imported_file = project_dir.join(imported_path);
    std::fs::create_dir_all(imported_file.parent().unwrap()).unwrap();
    std::fs::write(
        &imported_file,
        "<!doctype html>\n<html><head><style>#play { background-image: url(\"play.png\"); }</style></head><body><div id=\"play\"><span>Play</span></div></body></html>\n",
    )
    .unwrap();
    dispatch_ok(&mut host, refresh_scan_only_request());
    let imported_id = asset_id_for_path(&host, imported_path);
    let prepared = dispatch_json(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds")
            .with_argument("asset", imported_id.into()),
    );
    let prepared_markup = std::fs::read_to_string(&imported_file).unwrap();

    let snapshot = json!({
        "createdUiDocument": document_path,
        "insertedTemplate": inserted,
        "editedMarkupEvidence": {
            "button2Lines": lines_matching(&edited_markup, &["button-2", "#button-2", "width: 144px"]),
            "hasEditedText": edited_markup.contains(">Open Inventory</button>"),
            "hasCssWidth": edited_markup.contains("width: 144px;"),
            "hasAuthoredClass": edited_markup.contains("class=\"acacia-ui-button\""),
        },
        "preparedImportedDocument": {
            "response": prepared,
            "hasPlayId": prepared_markup.contains("id=\"play\" data-acacia-id=\"play\""),
            "hasSpanId": prepared_markup.contains("<span data-acacia-id=\"span\">Play</span>"),
            "keepsRelativeUrl": prepared_markup.contains("url(\"play.png\")"),
        },
    });

    assert_ux_snapshot(
        "ui_document_structure_authoring_routes_ux_contract_snapshot",
        normalize_snapshot(snapshot, Some(&project_dir)),
    );
}
