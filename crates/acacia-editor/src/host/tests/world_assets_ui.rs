use super::*;

#[cfg(feature = "editor-package-acacia-ui")]
fn enable_ui_package(host: &mut EditorHost) {
    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Packages.EnginePackages.SetEnabled")
            .with_argument("enabled", EditorHostValue::List(vec!["acacia-ui".into()])),
    );
    assert!(
        response.is_success(),
        "enabling UI package failed: {response:?}"
    );
}

#[test]
fn host_routes_world_document_surface() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);

    let current = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.World.WorldDocument.Current",
    ));

    assert!(current.is_success());
    let document = current.value.unwrap();
    let document_id = string_field(&document, "id").to_string();
    assert_eq!(string_field(&document, "path"), document_id);
    assert_eq!(string_field(&document, "name"), "main");

    let path = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Path")
            .with_argument("id", document_id.clone().into()),
    );
    assert_eq!(path.value.unwrap().as_str(), Some(document_id.as_str()));

    let name = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Name")
            .with_argument("id", document_id.clone().into()),
    );
    assert_eq!(name.value.unwrap().as_str(), Some("main"));

    let dirty = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldDocument.IsDirty")
            .with_argument("id", document_id.clone().into()),
    );
    assert_eq!(dirty.value.unwrap().as_bool(), Some(false));

    let roots = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Roots")
            .with_argument("id", document_id.clone().into()),
    );
    let EditorHostValue::List(root_ids) = roots.value.unwrap() else {
        panic!("expected root node id list");
    };
    assert!(!root_ids.is_empty());

    let opened = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Open")
            .with_argument("path", document_id.clone().into()),
    );
    assert!(opened.is_success());
    let opened_document = opened.value.unwrap();
    assert_eq!(string_field(&opened_document, "id"), document_id);

    let new_document_path = "assets/worlds/new.acacia";
    let created = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldDocument.New")
            .with_argument("path", new_document_path.into()),
    );
    assert!(created.is_success());
    let created_document = created.value.unwrap();
    assert_eq!(string_field(&created_document, "id"), new_document_path);
    assert_eq!(string_field(&created_document, "name"), "new");

    let stale_save = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldDocument.Save")
            .with_argument("id", document_id.into()),
    );
    let error = stale_save.error.unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(error.message.contains("is not the active world document"));

    let closed = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldDocument.Close")
            .with_argument("id", new_document_path.into()),
    );
    assert!(closed.is_success());

    let current_after_close = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.World.WorldDocument.Current",
    ));
    assert_eq!(current_after_close.value, Some(EditorHostValue::Null));

    let roots_after_close = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Roots")
            .with_argument("id", new_document_path.into()),
    );
    assert_eq!(
        roots_after_close.error.unwrap().kind,
        EditorHostErrorKind::State
    );
}

#[test]
fn host_routes_import_asset_job_into_service() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    let asset_path = project_dir.join("assets/custom/route.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "route").unwrap();

    let enqueue = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Service.Jobs.EnqueueImportAsset")
            .with_argument("path", "assets/custom/route.txt".into()),
    );
    let job_id = enqueue.value.unwrap().as_u64().unwrap();
    let run = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Service.Jobs.Run")
            .with_argument("id", job_id.into()),
    );

    assert!(run.is_success());
    assert!(host
        .service()
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/route.txt"
            && asset.lifecycle_state.label() == "Imported"));
}

#[test]
fn host_refresh_route_scan_only_then_import_stale() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/refresh.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "v1").unwrap();
    assert_eq!(
        service.import_asset("assets/custom/refresh.txt").status,
        EditorCommandStatus::Succeeded
    );
    let mut host = EditorHost::with_service(service);

    std::fs::write(&asset_path, "updated").unwrap();
    let scan = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Refresh")
            .with_argument("options", object([("mode", "ScanOnly".to_string().into())])),
    );

    assert!(scan.is_success());
    let scan_value = scan.value.as_ref().expect("refresh returns counts");
    assert_eq!(i64_field(scan_value, "staleCount"), 1);
    assert_eq!(i64_field(scan_value, "importedCount"), 0);
    assert!(host
        .service()
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/refresh.txt"
            && asset.lifecycle_state.label() == "Import Stale"));

    let import = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Refresh").with_argument(
            "options",
            object([("mode", "ImportStale".to_string().into())]),
        ),
    );

    assert!(import.is_success());
    let import_value = import.value.as_ref().expect("refresh returns counts");
    assert_eq!(i64_field(import_value, "staleCount"), 1);
    assert_eq!(i64_field(import_value, "importedCount"), 1);
    assert!(host
        .service()
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/refresh.txt"
            && asset.lifecycle_state.label() == "Imported"));
}

#[test]
fn host_refresh_route_rejects_missing_or_unknown_mode() {
    let mut host = EditorHost::new();

    let missing = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.Assets.EditorAssets.Refresh",
    ));
    assert_eq!(
        missing.error.expect("missing options fails").kind,
        EditorHostErrorKind::InvalidArguments
    );

    let unknown = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Refresh").with_argument(
            "options",
            object([("mode", "AutoImport".to_string().into())]),
        ),
    );
    let error = unknown.error.expect("unknown mode fails");
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains("unknown asset refresh mode"));
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn host_routes_ui_document_element_field_edit() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    enable_ui_package(&mut host);

    let created = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    assert!(created.is_success());
    let document_path = created.value.unwrap().as_str().unwrap().to_string();
    let asset_id = host
        .service()
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == document_path)
        .unwrap()
        .id
        .clone();

    let edited = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetElementField")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("element", "title".into())
            .with_argument("field", "text".into())
            .with_argument("value", "Health".into()),
    );
    assert!(edited.is_success());
    let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
    assert!(markup.contains(">Health</label>"));

    let readonly_id = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetElementField")
            .with_argument("asset", asset_id.into())
            .with_argument("element", "title".into())
            .with_argument("field", "attr:data-acacia-id".into())
            .with_argument("value", "other".into()),
    );
    assert_eq!(
        readonly_id.error.unwrap().kind,
        EditorHostErrorKind::Validation
    );
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn host_routes_ui_document_stylesheet_field_edit() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    enable_ui_package(&mut host);

    let created = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    assert!(created.is_success());
    let document_path = created.value.unwrap().as_str().unwrap().to_string();
    let document_file = project_dir.join(&document_path);
    let stylesheet_file = document_file.parent().unwrap().join("theme.css");
    std::fs::write(&stylesheet_file, ".root {\n  color: white;\n}\n").unwrap();
    let markup = std::fs::read_to_string(&document_file).unwrap().replace(
        "<head>",
        "<head>\n<link rel=\"stylesheet\" href=\"theme.css\" />",
    );
    std::fs::write(&document_file, markup).unwrap();
    host.service_mut().refresh_assets();
    let asset_id = host
        .service()
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == document_path)
        .unwrap()
        .id
        .clone();

    let edited = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStylesheetField")
            .with_argument("asset", asset_id.into())
            .with_argument("href", "theme.css".into())
            .with_argument("field", "decl:0:0".into())
            .with_argument("value", "#fff".into()),
    );

    assert!(edited.is_success());
    assert_eq!(
        std::fs::read_to_string(&stylesheet_file).unwrap(),
        ".root {\n  color: #fff;\n}\n"
    );
}

#[test]
fn host_routes_css_asset_stylesheet_field_edit() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    let stylesheet_file = project_dir.join("assets/ui/theme.css");
    std::fs::create_dir_all(stylesheet_file.parent().unwrap()).unwrap();
    std::fs::write(&stylesheet_file, ".root {\n  color: white;\n}\n").unwrap();
    host.service_mut().refresh_assets();
    let asset_id = host
        .service()
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/ui/theme.css")
        .expect("CSS asset should be imported")
        .id
        .clone();

    let edited = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Assets.CssAssets.SetStylesheetField")
            .with_argument("asset", asset_id.into())
            .with_argument("field", "decl:0:0".into())
            .with_argument("value", "#fff".into()),
    );

    assert!(edited.is_success());
    assert_eq!(
        std::fs::read_to_string(&stylesheet_file).unwrap(),
        ".root {\n  color: #fff;\n}\n"
    );
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn host_routes_ui_document_style_property_edit() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    enable_ui_package(&mut host);

    let created = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    assert!(created.is_success());
    let document_path = created.value.unwrap().as_str().unwrap().to_string();
    let asset_id = host
        .service()
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == document_path)
        .unwrap()
        .id
        .clone();

    let edited = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStyleProperty")
            .with_argument("asset", asset_id.into())
            .with_argument("element", "panel-root".into())
            .with_argument("property", "padding".into())
            .with_argument("value", "20px".into()),
    );

    assert!(edited.is_success());
    let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
    assert!(markup.contains("#panel-root { padding: 20px; }"));
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn host_routes_ui_document_template_insert_and_undo() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    enable_ui_package(&mut host);

    let created = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    assert!(created.is_success());
    let document_path = created.value.unwrap().as_str().unwrap().to_string();
    let asset_id = host
        .service()
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == document_path)
        .unwrap()
        .id
        .clone();

    let inserted = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.UI.UIDocuments.InsertElementTemplate")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("parent", "panel-root".into())
            .with_argument("template", "button".into()),
    );
    assert!(inserted.is_success());
    assert_eq!(inserted.value.unwrap().as_str(), Some("button-2"));
    let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
    assert!(markup.contains("data-acacia-id=\"button-2\""));
    assert!(markup.contains("class=\"acacia-ui-button\""));
    assert!(markup.contains(".acacia-ui-button"));

    let inserted_image = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.UI.UIDocuments.InsertElementTemplate")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("parent", "panel-root".into())
            .with_argument("template", "image".into()),
    );
    assert!(inserted_image.is_success());
    assert_eq!(inserted_image.value.unwrap().as_str(), Some("image"));
    let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
    assert!(markup.contains("data-acacia-id=\"image\""));
    assert!(markup.contains("class=\"acacia-ui-image\""));
    assert!(markup.contains(".acacia-ui-image"));

    let inserted_custom = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.UI.UIDocuments.InsertElementTemplate")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("parent", "panel-root".into())
            .with_argument("template", "custom-widget".into()),
    );
    assert!(inserted_custom.is_success());
    assert_eq!(
        inserted_custom.value.unwrap().as_str(),
        Some("custom-widget")
    );
    let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
    assert!(markup.contains(
        "<custom-widget data-acacia-id=\"custom-widget\" id=\"custom-widget\"></custom-widget>"
    ));

    let undone = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Undo.EditorUndo.Undo",
    ));
    assert!(undone.is_success());
    let undone = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Undo.EditorUndo.Undo",
    ));
    assert!(undone.is_success());
    let undone = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Undo.EditorUndo.Undo",
    ));
    assert!(undone.is_success());
    let undone_markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
    assert!(!undone_markup.contains("data-acacia-id=\"button-2\""));
    assert!(!undone_markup.contains("data-acacia-id=\"image\""));
    assert!(!undone_markup.contains("data-acacia-id=\"custom-widget\""));
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn host_routes_ui_document_prepare_authoring_ids_and_undo() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let document_path = project_dir.join("assets/ui/imported.html");
    std::fs::create_dir_all(document_path.parent().unwrap()).unwrap();
    std::fs::write(
        &document_path,
        "<!doctype html>\n<html><head><style>#play { background-image: url(\"play.png\"); }</style></head><body><div id=\"play\"><span>Play</span></div></body></html>\n",
    )
    .unwrap();
    service.register_asset("assets/ui/imported.html");
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/ui/imported.html")
        .unwrap()
        .id
        .clone();
    let mut host = EditorHost::with_service(service);
    enable_ui_package(&mut host);

    let prepared = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds")
            .with_argument("asset", asset_id.into()),
    );
    assert!(prepared.is_success());
    let markup = std::fs::read_to_string(&document_path).unwrap();
    assert!(markup.contains("id=\"play\" data-acacia-id=\"play\""));
    assert!(markup.contains("<span data-acacia-id=\"span\">Play</span>"));
    assert!(markup.contains("url(\"play.png\")"));

    let undone = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Undo.EditorUndo.Undo",
    ));
    assert!(undone.is_success());
    let undone_markup = std::fs::read_to_string(&document_path).unwrap();
    assert!(!undone_markup.contains("data-acacia-id"));
}

#[test]
fn host_routes_asset_rename_delete_and_undo() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/player.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "player").unwrap();
    service.register_asset("assets/custom/player.txt");
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .unwrap()
        .id
        .clone();
    let mut host = EditorHost::with_service(service);

    let renamed = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Assets.EditorAssets.Rename")
            .with_argument("id", asset_id.clone().into())
            .with_argument("newName", "hero.txt".into()),
    );
    assert!(renamed.is_success());
    assert!(project_dir.join("assets/custom/hero.txt").exists());

    let undone = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Undo.EditorUndo.Undo",
    ));
    assert!(undone.is_success());
    assert!(project_dir.join("assets/custom/player.txt").exists());

    let deleted = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Assets.EditorAssets.Delete")
            .with_argument("id", asset_id.into()),
    );
    assert!(deleted.is_success());
    assert!(!project_dir.join("assets/custom/player.txt").exists());
}

#[test]
fn host_routes_asset_preview_reports_image_dimensions() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let texture_dir = project_dir.join("assets/textures");
    std::fs::create_dir_all(&texture_dir).unwrap();
    let mut image = image::RgbaImage::new(17, 9);
    for pixel in image.pixels_mut() {
        *pixel = image::Rgba([255, 255, 255, 255]);
    }
    image.save(texture_dir.join("hero.png")).unwrap();
    service.register_asset("assets/textures/hero.png");
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/textures/hero.png")
        .unwrap()
        .id
        .clone();
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.GetPreview")
            .with_argument("id", asset_id.clone().into()),
    );

    assert!(response.is_success());
    let value = response.value.unwrap();
    assert_eq!(string_field(&value, "asset"), asset_id);
    assert_eq!(u64_field(&value, "width"), 17);
    assert_eq!(u64_field(&value, "height"), 9);
    assert_eq!(
        object_field_value(&value, "texture"),
        &EditorHostValue::Null
    );
}

#[test]
fn host_routes_asset_preview_fails_for_missing_image_source() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    service.register_asset("assets/textures/missing.png");
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/textures/missing.png")
        .unwrap()
        .id
        .clone();
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.GetPreview")
            .with_argument("id", asset_id.into()),
    );

    let error = response.error.expect("missing source should be explicit");
    assert_eq!(error.kind, EditorHostErrorKind::Asset);
    assert!(error.message.contains("could not be read"));
}
