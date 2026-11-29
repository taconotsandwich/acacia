use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};
struct EditorFixture {
    host: EditorHost,
    session: EditorSession,
}
impl EditorFixture {
    fn with_session(session: EditorSession) -> Self {
        Self {
            host: EditorHost::new(),
            session,
        }
    }
    fn dispatch(&mut self, request: EditorHostRequest) -> EditorHostResponse {
        self.host.dispatch(&mut self.session, request)
    }
}
fn enable_ui_package(host: &mut EditorFixture) {
    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Packages.EnginePackages.SetEnabled")
            .with_argument("enabled", EditorHostValue::List(vec!["acacia-ui".into()])),
    );
    assert!(
        response.is_success(),
        "enabling UI package failed: {response:?}"
    );
}

#[test]
fn host_ui_authoring_requires_ui_package() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("ui-package-boundary");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );

    let error = response.error.expect("UI authoring must be rejected");
    assert_eq!(error.kind, EditorHostErrorKind::Validation);
    assert!(error.message.contains("acacia-ui"));
    assert!(!project_dir.join("assets/ui/hud.html").exists());
}

#[test]
fn host_routes_ui_document_element_field_edit() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    enable_ui_package(&mut host);

    let created = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    assert!(created.is_success());
    let document_path = created.value.unwrap().as_str().unwrap().to_string();
    let asset_id = host
        .session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == document_path)
        .unwrap()
        .id
        .clone();

    let edited = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.UI.UIDocuments.SetElementField")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("element", "title".into())
            .with_argument("field", "text".into())
            .with_argument("value", "Health".into()),
    );
    assert!(edited.is_success());
    let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
    assert!(markup.contains(">Health</label>"));

    let readonly_id = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.UI.UIDocuments.SetElementField")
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

#[test]
fn host_routes_ui_document_stylesheet_field_edit() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    enable_ui_package(&mut host);

    let created = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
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
    host.session.refresh_assets();
    let asset_id = host
        .session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == document_path)
        .unwrap()
        .id
        .clone();

    let edited = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.UI.UIDocuments.SetStylesheetField")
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
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    enable_ui_package(&mut host);
    let stylesheet_file = project_dir.join("assets/ui/theme.css");
    std::fs::create_dir_all(stylesheet_file.parent().unwrap()).unwrap();
    std::fs::write(&stylesheet_file, ".root {\n  color: white;\n}\n").unwrap();
    host.session.refresh_assets();
    let asset_id = host
        .session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/ui/theme.css")
        .expect("CSS asset should be imported")
        .id
        .clone();

    let edited = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.CssAssets.SetStylesheetField")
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

#[test]
fn host_routes_ui_document_style_property_edit() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    enable_ui_package(&mut host);

    let created = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    assert!(created.is_success());
    let document_path = created.value.unwrap().as_str().unwrap().to_string();
    let asset_id = host
        .session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == document_path)
        .unwrap()
        .id
        .clone();

    let edited = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.UI.UIDocuments.SetStyleProperty")
            .with_argument("asset", asset_id.into())
            .with_argument("element", "panel-root".into())
            .with_argument("property", "padding".into())
            .with_argument("value", "20px".into()),
    );

    assert!(edited.is_success());
    let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
    assert!(markup.contains("#panel-root { padding: 20px; }"));
}

#[test]
fn host_routes_ui_document_template_insert_and_undo() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    enable_ui_package(&mut host);

    let created = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    assert!(created.is_success());
    let document_path = created.value.unwrap().as_str().unwrap().to_string();
    let asset_id = host
        .session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == document_path)
        .unwrap()
        .id
        .clone();

    let inserted = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.UI.UIDocuments.InsertElementTemplate")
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
        EditorHostRequest::new("Acacia.Editor.UI.UIDocuments.InsertElementTemplate")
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

    let undone = host.dispatch(EditorHostRequest::new("Acacia.Editor.Undo.EditorUndo.Undo"));
    assert!(undone.is_success());
    let undone = host.dispatch(EditorHostRequest::new("Acacia.Editor.Undo.EditorUndo.Undo"));
    assert!(undone.is_success());
    let undone_markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
    assert!(!undone_markup.contains("data-acacia-id=\"button-2\""));
    assert!(!undone_markup.contains("data-acacia-id=\"image\""));
}

#[test]
fn host_routes_ui_document_prepare_authoring_ids_and_undo() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let document_path = project_dir.join("assets/ui/imported.html");
    std::fs::create_dir_all(document_path.parent().unwrap()).unwrap();
    std::fs::write(
        &document_path,
        "<!doctype html>\n<html><head><style>#play { background-image: url(\"play.png\"); }</style></head><body><div id=\"play\"><span>Play</span></div></body></html>\n",
    )
    .unwrap();
    let mut host = EditorFixture::with_session(session);
    enable_ui_package(&mut host);
    host.session.register_asset("assets/ui/imported.html");
    let asset_id = host
        .session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/ui/imported.html")
        .unwrap()
        .id
        .clone();

    let prepared = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds")
            .with_argument("asset", asset_id.into()),
    );
    assert!(prepared.is_success());
    let markup = std::fs::read_to_string(&document_path).unwrap();
    assert!(markup.contains("id=\"play\" data-acacia-id=\"play\""));
    assert!(markup.contains("<span data-acacia-id=\"span\">Play</span>"));
    assert!(markup.contains("url(\"play.png\")"));

    let undone = host.dispatch(EditorHostRequest::new("Acacia.Editor.Undo.EditorUndo.Undo"));
    assert!(undone.is_success());
    let undone_markup = std::fs::read_to_string(&document_path).unwrap();
    assert!(!undone_markup.contains("data-acacia-id"));
}
