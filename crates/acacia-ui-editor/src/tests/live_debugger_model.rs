use std::cell::RefCell;
use std::path::Path;

use acacia_app::{SortLayer, SortOrder};
use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{NewNodeParent, NodeDimension};
use acacia_editor_play::backend_contract::minimal_world;
use acacia_editor_play::{PlayError, PlayModeBackend, PlaySessionStart, PlayStepResult, PlayViewport};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_inspection::{
    InspectionReply, InspectionRequest, InspectionTransport, InspectionUnavailable, PlaySessionId,
};
use acacia_node::{NodeComponentRegistry, NodeFile};
use acacia_ui_mount::inspection::{
    UI_INSPECTION_DOMAIN, UICanvasInspection, UICanvasRenderMode, UICanvasScaleMode, UIComputedStyleEntry,
    UIElementIdSnapshot, UIElementInspection, UIElementStyleDetail, UIInspectionQuery, decode_ui_query,
    encode_ui_canvas,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use uuid::Uuid;

type BackendJob = Box<dyn FnOnce(&mut RuntimePlayBackend, &str) + Send>;

struct WorkerState {
    tx: Option<std::sync::mpsc::Sender<BackendJob>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

struct HeadlessUIPlayBackend {
    // Keep RuntimePlayBackend on one dedicated worker thread so this test backend remains Send
    // even when workspace feature unification enables `acacia-editor-runtime/project-tests`.
    state: std::sync::Mutex<WorkerState>,
}

impl std::fmt::Debug for HeadlessUIPlayBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeadlessUIPlayBackend").finish_non_exhaustive()
    }
}

impl Drop for HeadlessUIPlayBackend {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.lock() {
            drop(guard.tx.take());
            if let Some(handle) = guard.handle.take() {
                let _ = handle.join();
            }
        }
    }
}

impl HeadlessUIPlayBackend {
    fn new(hud_asset_id: String) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<BackendJob>();
        let handle = std::thread::spawn(move || {
            let mut inner =
                RuntimePlayBackend::new(&[]).with_inspection_provider(acacia_ui::inspection::UIInspectionProvider);
            while let Ok(job) = rx.recv() {
                job(&mut inner, &hud_asset_id);
            }
        });
        Self {
            state: std::sync::Mutex::new(WorkerState {
                tx: Some(tx),
                handle: Some(handle),
            }),
        }
    }

    fn call<R: Send + 'static>(&self, op: impl FnOnce(&mut RuntimePlayBackend, &str) -> R + Send + 'static) -> R {
        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        let guard = self.state.lock().expect("headless UI play backend lock poisoned");
        let tx = guard.tx.as_ref().expect("headless UI play backend already dropped");
        tx.send(Box::new(move |inner, hud_asset_id| {
            let _ = reply_tx.send(op(inner, hud_asset_id));
        }))
        .expect("headless UI play backend worker stopped");
        drop(guard);
        reply_rx.recv().expect("headless UI play backend reply dropped")
    }
}

fn enter_headless_ui(
    inner: &mut RuntimePlayBackend,
    hud_asset_id: &str,
    project_root: &Path,
) -> Result<PlayStepResult, PlayError> {
    let manifest_path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&project_root)).unwrap();
    let orig_manifest = std::fs::read_to_string(&manifest_path)
        .map_err(|err| PlayError::backend(format!("read <name>.acaprj: {err}")))?;
    let mut doc: toml_edit::DocumentMut = orig_manifest
        .parse()
        .map_err(|err| PlayError::backend(format!("parse <name>.acaprj: {err}")))?;
    doc["engine"]["packages"] = toml_edit::value(toml_edit::Array::new());
    std::fs::write(&manifest_path, doc.to_string())
        .map_err(|err| PlayError::backend(format!("write temp <name>.acaprj: {err}")))?;
    let settings_dir = project_root.join("settings");
    if settings_dir.exists() {
        let _ = std::fs::remove_dir_all(&settings_dir);
    }
    let step_res = inner.enter(PlaySessionStart::new(&minimal_world(), project_root));
    let _ = std::fs::write(&manifest_path, orig_manifest);
    let step = step_res?;
    let play = inner.play_session_mut().ok_or(PlayError::NotActive)?;
    let app = play.app_mut();
    app.add_plugin(acacia_ui::UIPlugin);
    let deserialize = app
        .world
        .resource::<NodeComponentRegistry>()
        .get_by_name("UICanvas")
        .ok_or_else(|| PlayError::backend("missing UICanvas descriptor"))?
        .deserialize_fn
        .clone();
    let mut table = acacia_binary::Table::new();
    table.insert("Document".into(), acacia_binary::Value::String(hud_asset_id.to_owned()));
    table.insert(
        "RenderMode".into(),
        acacia_binary::Value::String("ScreenSpaceOverlay".into()),
    );
    table.insert(
        "ReferenceResolution".into(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(800.0),
            acacia_binary::Value::Float(600.0),
        ]),
    );
    table.insert("MatchWidthOrHeight".into(), acacia_binary::Value::Float(0.5));
    table.insert("PixelsPerUnit".into(), acacia_binary::Value::Float(100.0));
    table.insert(
        "WorldSize".into(),
        acacia_binary::Value::Array(vec![acacia_binary::Value::Float(1.0), acacia_binary::Value::Float(1.0)]),
    );
    let asset_uuid =
        Uuid::parse_str(hud_asset_id).map_err(|err| PlayError::backend(format!("invalid hud asset id: {err}")))?;
    let asset_id = acacia_core::AssetId::from_uuid(asset_uuid);
    let markup = std::fs::read_to_string(project_root.join("assets/ui/hud.html"))
        .map_err(|err| PlayError::backend(format!("read hud markup: {err}")))?;
    let authoring_manifest = acacia_ui_compiler::assemble_authoring_manifest(&[])
        .map_err(|err| PlayError::backend(format!("ui authoring manifest: {err}")))?;
    let compiled = acacia_ui_compiler::compile_ui_document("assets/ui/hud.html", &markup, &authoring_manifest)
        .map_err(|err| PlayError::backend(format!("compile hud.html: {err}")))?;
    app.world
        .resource_mut::<acacia_ui_mount::UIDocumentAssets>()
        .insert(asset_id, compiled);
    let entity = app.world.spawn();
    app.world.assign_id(entity);
    deserialize(&mut app.world, entity, &acacia_binary::Value::Table(table))
        .map_err(|err| PlayError::backend(format!("headless UICanvas deserialize failed: {err}")))?;
    Ok(step)
}

impl PlayModeBackend for HeadlessUIPlayBackend {
    fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError> {
        self.call(move |inner, _| inner.set_viewport(viewport))
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let PlaySessionStart { project_root, .. } = start;
        let project_root = project_root.to_path_buf();
        self.call(move |inner, hud_asset_id| enter_headless_ui(inner, hud_asset_id, &project_root))
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        self.call(move |inner, _| inner.step(frames))
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.call(|inner, _| inner.exit())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.call(|inner, _| inner.snapshot())
    }

    fn inspection_session(&self) -> Option<PlaySessionId> {
        self.call(|inner, _| inner.inspection_session())
    }

    fn inspect(&mut self, request: InspectionRequest) -> InspectionReply {
        self.call(move |inner, _| inner.inspect(request))
    }

    fn inspection_command(&mut self, request: InspectionRequest) -> InspectionReply {
        self.call(move |inner, _| inner.inspection_command(request))
    }

    fn is_active(&self) -> bool {
        self.call(|inner, _| inner.is_active())
    }

    fn scripts_loaded(&self) -> bool {
        self.call(|inner, _| inner.scripts_loaded())
    }
}

impl InspectionTransport for HeadlessUIPlayBackend {
    fn session(&self) -> Option<PlaySessionId> {
        self.call(|inner, _| InspectionTransport::session(inner))
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        self.call(move |inner, _| InspectionTransport::capture(inner, request))
    }

    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        self.call(move |inner, _| InspectionTransport::command(inner, request))
    }
}

use super::*;
use crate::routes::api::EDITOR_SESSION_LIVE_DEBUGGER_INSPECT;
use crate::session::{UIInspecting, UIInspectionSession};

#[derive(Default)]
struct MockPlayRoutes {
    session: Option<String>,
    refusal: Option<(&'static str, &'static str)>,
    canvases: Vec<UICanvasInspection>,
    last_query: Option<UIInspectionQuery>,
}

fn sample_canvas(id: Uuid, path: &str) -> UICanvasInspection {
    UICanvasInspection {
        canvas_entity: id,
        document_instance: 7,
        generation: 1,
        render_mode: UICanvasRenderMode::ScreenSpaceOverlay,
        scale_mode: UICanvasScaleMode::ConstantPixelSize,
        sort_layer: SortLayer::new(1),
        sort_order: SortOrder::new(0),
        target_window: 1,
        document_asset: None,
        document_path: Some(path.to_string()),
        reference_resolution: [800.0, 600.0],
        viewport_size: Some([800.0, 600.0]),
        root_node: 0,
        focused_node: Some(2),
        hovered_node: Some(2),
        pressed_node: None,
        elements: vec![
            UIElementInspection {
                node_index: 0,
                element_id: UIElementIdSnapshot { slot: 1, generation: 1 },
                authored_id: None,
                id_attr: None,
                tag: "html".to_string(),
                classes: vec![],
                parent_node: None,
                children: vec![1],
                depth: 0,
                layout_rect: Some([0.0, 0.0, 800.0, 600.0]),
                content_rect: Some([0.0, 0.0, 800.0, 600.0]),
                clip_rect: None,
                visible: true,
                display_none: false,
                interactive: false,
                focused: false,
                hovered: false,
                pressed: false,
                disabled: false,
                text_preview: None,
                computed_styles: vec![],
            },
            UIElementInspection {
                node_index: 1,
                element_id: UIElementIdSnapshot { slot: 2, generation: 1 },
                authored_id: Some("hud-panel".to_string()),
                id_attr: Some("hud".to_string()),
                tag: "div".to_string(),
                classes: vec!["panel".to_string()],
                parent_node: Some(0),
                children: vec![2],
                depth: 1,
                layout_rect: Some([10.0, 20.0, 300.0, 100.0]),
                content_rect: Some([18.0, 28.0, 284.0, 84.0]),
                clip_rect: Some([10.0, 20.0, 300.0, 100.0]),
                visible: true,
                display_none: false,
                interactive: false,
                focused: false,
                hovered: false,
                pressed: false,
                disabled: false,
                text_preview: None,
                computed_styles: vec![UIComputedStyleEntry {
                    property: "background-color".to_string(),
                    value: "#102030".to_string(),
                    non_initial: true,
                    inherited: false,
                }],
            },
            UIElementInspection {
                node_index: 2,
                element_id: UIElementIdSnapshot { slot: 3, generation: 1 },
                authored_id: Some("cta-btn".to_string()),
                id_attr: Some("start".to_string()),
                tag: "button".to_string(),
                classes: vec!["primary".to_string()],
                parent_node: Some(1),
                children: vec![],
                depth: 2,
                layout_rect: Some([20.0, 30.0, 120.0, 40.0]),
                content_rect: Some([24.0, 30.0, 112.0, 40.0]),
                clip_rect: Some([10.0, 20.0, 300.0, 100.0]),
                visible: true,
                display_none: false,
                interactive: true,
                focused: true,
                hovered: true,
                pressed: false,
                disabled: false,
                text_preview: Some("Start".to_string()),
                computed_styles: vec![
                    UIComputedStyleEntry {
                        property: "color".to_string(),
                        value: "#ff0000".to_string(),
                        non_initial: true,
                        inherited: true,
                    },
                    UIComputedStyleEntry {
                        property: "display".to_string(),
                        value: "block".to_string(),
                        non_initial: false,
                        inherited: false,
                    },
                ],
            },
        ],
        selected_computed_styles: None,
    }
}

fn dispatch_mock(
    state: &RefCell<MockPlayRoutes>,
) -> impl Fn(&str, Value) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> + '_ {
    move |route, args| {
        let mut s = state.borrow_mut();
        match route {
            "Acacia.Editor.Session.Play.Session" => Ok(json!({ "session": s.session })),
            "Acacia.Editor.Session.Play.Inspect" => {
                assert_eq!(args["domain"], UI_INSPECTION_DOMAIN);
                let query_b64 = args["query"].as_str().unwrap_or("");
                let query_bytes = if query_b64.is_empty() {
                    Vec::new()
                } else {
                    STANDARD.decode(query_b64).unwrap()
                };
                let parsed = if query_bytes.is_empty() {
                    UIInspectionQuery::default()
                } else {
                    decode_ui_query(&query_bytes).unwrap()
                };
                s.last_query = Some(parsed.clone());
                if let Some((reason, detail)) = s.refusal {
                    return Ok(json!({ "status": "unavailable", "reason": reason, "detail": detail }));
                }
                let records: Vec<Value> = s
                    .canvases
                    .iter()
                    .map(|canvas| {
                        let mut c = canvas.clone();
                        if let Some(node) = parsed.selected_node
                            && let Some(el) = c.elements.iter().find(|e| e.node_index == node)
                        {
                            c.selected_computed_styles = Some(UIElementStyleDetail {
                                node_index: el.node_index,
                                element_id: el.element_id,
                                entries: el.computed_styles.clone(),
                            });
                        }
                        let payload = encode_ui_canvas(&c).unwrap();
                        json!({
                            "entity": c.canvas_entity.to_string(),
                            "payload": STANDARD.encode(payload),
                        })
                    })
                    .collect();
                Ok(json!({
                    "status": "ok",
                    "session": s.session,
                    "frame": 42,
                    "records": records,
                }))
            }
            other => panic!("unexpected route {other}"),
        }
    }
}

#[test]
fn debugger_model_tracks_session_tree_selection_style_filters_and_clears_on_exit() {
    let canvas_a = Uuid::new_v4();
    let canvas_b = Uuid::new_v4();
    let mock = RefCell::new(MockPlayRoutes {
        session: None,
        refusal: None,
        canvases: vec![
            sample_canvas(canvas_a, "assets/ui/hud.html"),
            sample_canvas(canvas_b, "assets/ui/pause.html"),
        ],
        last_query: None,
    });
    let mut model = UILiveDebuggerModel::default();
    model.refresh(&dispatch_mock(&mock)).unwrap();
    assert!(model.session().is_none());
    assert!(model.tree_rows().is_empty());

    mock.borrow_mut().session = Some(PlaySessionId::fresh().to_string());
    model.refresh(&dispatch_mock(&mock)).unwrap();
    assert_eq!(model.frame(), Some(42));
    assert_eq!(model.canvases().len(), 2);
    assert_eq!(model.tree_rows().len(), 3);
    assert!(model.tree_rows()[1].label.contains("#hud [hud-panel] .panel"));
    assert_eq!(model.tree_rows()[2].flags, "focus hover");

    model.select_node(Some(2));
    model.refresh(&dispatch_mock(&mock)).unwrap();
    assert!(model.selected_view().title.contains("<button>#start [cta-btn]"));
    assert!(model.selected_view().layout_rect.contains("w=120.0"));
    assert!(model.selected_view().flags.contains("hover=true"));
    assert_eq!(model.style_rows().len(), 1);
    assert_eq!(model.style_rows()[0].property, "color");

    model.toggle_show_initial_styles();
    model.refresh(&dispatch_mock(&mock)).unwrap();
    assert_eq!(model.style_rows().len(), 2);

    model.set_style_filter("col");
    assert_eq!(model.style_rows().len(), 1);
    assert_eq!(model.style_rows()[0].property, "color");

    model.cycle_canvas();
    assert_eq!(model.selected_canvas().map(|c| c.canvas_entity), Some(canvas_b));

    mock.borrow_mut().refusal = Some(("stale_session", "session ended"));
    model.refresh(&dispatch_mock(&mock)).unwrap();
    assert!(model.canvases().is_empty());
    assert_eq!(model.status(), "session ended");

    mock.borrow_mut().session = None;
    mock.borrow_mut().refusal = None;
    model.refresh(&dispatch_mock(&mock)).unwrap();
    assert!(model.session().is_none());
    assert!(model.tree_rows().is_empty());
}

#[test]
fn debugger_model_prefers_selected_computed_styles_only_for_matching_node() {
    let canvas_id = Uuid::new_v4();
    let mut canvas = sample_canvas(canvas_id, "assets/ui/hud.html");
    canvas.elements[1].computed_styles.clear();
    canvas.selected_computed_styles = Some(UIElementStyleDetail {
        node_index: 2,
        element_id: canvas.elements[1].element_id,
        entries: vec![UIComputedStyleEntry {
            property: "padding-left".into(),
            value: "10px".into(),
            non_initial: true,
            inherited: false,
        }],
    });
    let session_id = PlaySessionId::fresh().to_string();
    let encoded = STANDARD.encode(encode_ui_canvas(&canvas).unwrap());
    let mut model = UILiveDebuggerModel::default();
    let call = |route: &str, _args: Value| -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        match route {
            "Acacia.Editor.Session.Play.Session" => Ok(json!({ "session": session_id })),
            "Acacia.Editor.Session.Play.Inspect" => Ok(json!({
                "status": "ok",
                "session": session_id,
                "frame": 1,
                "records": [{ "entity": canvas_id.to_string(), "payload": encoded }],
            })),
            other => panic!("unexpected route {other}"),
        }
    };
    model.refresh(&call).unwrap();
    model.select_node(Some(2));
    model.refresh(&call).unwrap();
    assert_eq!(model.style_rows().len(), 1);
    assert_eq!(model.style_rows()[0].property, "padding-left");
}

#[test]
fn runtime_play_session_exposes_live_ui_tree_and_styles_via_inspection_transport() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("ui-debugger-play");
    let html = r#"<!doctype html>
<html>
<head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#hud { display: flex; flex-direction: column; width: 260px; height: 96px; overflow: hidden; background-color: #182230; }
#cta { width: 120px; height: 32px; border-width: 0; padding-left: 10px; color: #ffcc00; }
#secret { display: none; }
</style></head>
<body>
  <div id="hud" acacia-id="hud-root" class="hud-box">
    <button id="cta" acacia-id="cta-btn" command="--go">Go</button>
    <label id="secret" acacia-id="secret-lbl">Hidden</label>
  </div>
</body>
</html>"#;

    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/ui")).unwrap();
    let host = EditorHost::new();
    let pkg = host.dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Project.EnginePackages.SetEnabled")
            .with_argument("enabled", EditorHostValue::List(vec!["acacia-ui".into()])),
    );
    assert!(pkg.is_success(), "{pkg:?}");
    std::fs::write(project_dir.join("assets/ui/hud.html"), html).unwrap();
    let refresh = host.dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Editor.Session.Assets.Refresh")
            .with_argument("options", EditorHostValue::from_json(json!({ "mode": "ImportStale" }))),
    );
    assert!(refresh.is_success(), "{refresh:?}");
    let imported = session.import_asset("assets/ui/hud.html");
    assert!(imported.is_success(), "{imported:?}");

    let hud_asset_id = session
        .assets()
        .iter()
        .find(|asset| asset.path == "assets/ui/hud.html")
        .expect("imported hud asset")
        .id
        .clone();

    assert!(
        session
            .new_world_with_root(Some("assets/worlds/main.acacia".into()), NodeDimension::D2)
            .is_success()
    );
    let (created, node_id) =
        session.create_node_with_options(Some("HudCanvas"), NewNodeParent::TopLevel, None, NodeDimension::D2);
    assert!(created.is_success());
    let canvas_id = node_id.unwrap();
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest
        .components
        .push(<acacia_ui_mount::UICanvas as acacia_node::NodeComponent>::component_descriptor());
    session.set_component_manifest(manifest);
    assert!(session.attach_component_to_node(&canvas_id, "UICanvas").is_success());
    assert!(
        session
            .set_node_component_field(&canvas_id, "UICanvas", "Document", &hud_asset_id)
            .is_success()
    );

    session
        .install_play_backend(HeadlessUIPlayBackend::new(hud_asset_id))
        .unwrap();

    let mut ui_session = UIInspectionSession::new();
    assert!(matches!(
        ui_session.refresh(&mut session),
        Err(InspectionUnavailable::NoSession)
    ));

    session.enter_play_mode().unwrap();
    session.pause_play_mode().unwrap();
    session.step_play_mode(2).unwrap();

    assert!(session.ui_inspection_session().is_some());
    ui_session.select_element(None, Some("cta-btn".into()));
    ui_session.refresh(&mut session).unwrap();
    let canvas = ui_session.active_canvas().expect("mounted Play UI canvas");
    assert_eq!(canvas.render_mode, UICanvasRenderMode::ScreenSpaceOverlay);
    let cta = ui_session.selected_element().expect("selected button element");
    assert_eq!(cta.id_attr.as_deref(), Some("cta"));
    assert_eq!(cta.text_preview.as_deref(), Some("Go"));
    assert!(cta.interactive);
    assert!(cta.visible);
    let border = cta.layout_rect.expect("layout rect");
    let content = cta.content_rect.expect("content rect");
    assert!((content[0] - (border[0] + 10.0)).abs() < 0.01);
    let styles = ui_session.selected_styles().expect("selected computed styles");
    assert!(
        styles
            .entries
            .iter()
            .any(|e| e.property == "color" && e.value == "#ffcc00" && e.non_initial)
    );

    // Exercise the package route `Acacia.Editor.Session.LiveDebugger.Inspect`.
    let route_reply = host.dispatch(
        &mut session,
        EditorHostRequest::new(EDITOR_SESSION_LIVE_DEBUGGER_INSPECT)
            .with_argument("elementId", "cta-btn".into())
            .with_argument("styleFilter", "padding".into())
            .with_argument("includeHidden", false.into()),
    );
    assert!(route_reply.is_success(), "{route_reply:?}");
    let route_json = serde_json::to_value(route_reply.value.unwrap()).unwrap();
    assert_eq!(route_json["status"], "ok");
    let route_canvases = route_json["canvases"].as_array().unwrap();
    assert_eq!(route_canvases.len(), 1);
    let elements = route_canvases[0]["elements"].as_array().unwrap();
    assert!(elements.iter().all(|el| el["id_attr"] != "secret"));
    let selected_entries = route_canvases[0]["selected_computed_styles"]["entries"]
        .as_array()
        .unwrap();
    assert!(
        selected_entries
            .iter()
            .any(|e| e["property"] == "padding-left" && e["value"] == "10px")
    );

    // Exercise `UILiveDebuggerModel` driving the standard generic Play inspection routes.
    let mut model = UILiveDebuggerModel::default();
    {
        let session_cell = RefCell::new(&mut session);
        model
            .refresh(&|api, args| {
                let mut req = EditorHostRequest::new(api);
                if let Some(map) = args.as_object() {
                    for (k, v) in map {
                        req = req.with_argument(k.clone(), EditorHostValue::from_json(v.clone()));
                    }
                }
                let resp = host.dispatch(&mut session_cell.borrow_mut(), req);
                if let Some(err) = resp.error {
                    return Err(err.message.into());
                }
                Ok(serde_json::to_value(resp.value.unwrap_or(EditorHostValue::Null)).unwrap())
            })
            .unwrap();
    }
    assert_eq!(model.canvases().len(), 1);
    assert!(model.tree_rows().iter().any(|r| r.label.contains("#cta [cta-btn]")));

    session.exit_play_mode().unwrap();
    assert!(matches!(
        ui_session.refresh(&mut session),
        Err(InspectionUnavailable::NoSession)
    ));
}

#[cfg(feature = "shell")]
#[test]
fn embedded_live_debugger_document_compiles_with_expected_controls() {
    let embedded = acacia_editor_rs::__private::EDITOR_PACKAGE_ASSETS
        .iter()
        .find(|asset| asset.package == "acacia-ui" && asset.path == "ui-live-debugger.html")
        .expect("ui-live-debugger.html embedded into package assets");
    let (_asset, document) = acacia_ui_core::UINodeDocument::from_node_bytes(embedded.bytes).unwrap();
    let dom_ids: Vec<&str> = document
        .nodes
        .iter()
        .filter_map(|node| match &node.kind {
            acacia_ui_core::node_document::UINodeKind::Element(element) => element.dom_id.as_deref(),
            acacia_ui_core::node_document::UINodeKind::Text(_) => None,
        })
        .collect();
    for expected in [
        "ui-live-debugger",
        "ui-debug-refresh",
        "ui-debug-canvas",
        "ui-debug-hidden",
        "ui-debug-initial",
        "ui-debug-filter",
        "ui-debug-status",
        "ui-debug-canvas-info",
        "ui-debug-tree",
        "ui-debug-selected-title",
        "ui-debug-layout-rect",
        "ui-debug-content-rect",
        "ui-debug-clip-rect",
        "ui-debug-flags",
        "ui-debug-text-preview",
        "ui-debug-styles",
    ] {
        assert!(
            dom_ids.contains(&expected),
            "missing element id {expected} in ui-live-debugger.html"
        );
    }
}
