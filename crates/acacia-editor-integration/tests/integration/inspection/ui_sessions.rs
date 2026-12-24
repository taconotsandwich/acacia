//! End-to-end Play UI Live Debugger verification: proves identical tree,
//! geometry, flag, and computed-style snapshots over `InspectionTransport`
//! between in-process `RuntimePlayBackend` and out-of-process `IpcPlayBackend`.

use std::cell::RefCell;

use acacia_editor::host::EditorHost;
use acacia_editor::play::PlayModeBackend;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{NewNodeParent, NodeDimension};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_inspection::InspectionUnavailable;
use acacia_ui_editor::live_debugger::model::UILiveDebuggerModel;
use acacia_ui_editor::routes::api::EDITOR_SESSION_LIVE_DEBUGGER_INSPECT;
use acacia_ui_editor::session::{UIInspecting, UIInspectionSession};
use acacia_ui_mount::inspection::{UICanvasInspection, UIInspectionQuery};
use serde_json::Value;

use super::send_play_backend::SendRuntimePlayBackend;

const HUD_HTML: &str = r#"<!doctype html>
<html>
<head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#hud { display: flex; flex-direction: row; width: 320px; height: 80px; overflow: hidden; background-color: #101820; }
#badge { width: 96px; height: 32px; padding-left: 6px; color: #00e0aa; }
#muted { display: none; }
</style></head>
<body>
  <div id="hud" acacia-id="hud-root" class="hud">
    <button id="badge" acacia-id="badge-btn" command="--ping">Ready</button>
    <span id="muted" acacia-id="muted-lbl">Off</span>
  </div>
</body>
</html>"#;

fn setup_ui_project(project_dir: &std::path::Path) -> EditorSession {
    crate::initialize_editor_registry();
    let (_, _) = EditorSession::create_project(project_dir, None).unwrap();
    let (host, mut session) = acacia_editor_host::project_init::open_project(project_dir).unwrap();
    std::fs::create_dir_all(project_dir.join("assets/ui")).unwrap();
    let pkg = host.dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Project.EnginePackages.SetEnabled")
            .with_argument("enabled", EditorHostValue::List(vec!["acacia-ui".into()])),
    );
    assert!(pkg.is_success(), "{pkg:?}");
    acacia_gpu_test_support::play_project_on_linked_gpu(project_dir);
    std::fs::write(project_dir.join("assets/ui/hud.html"), HUD_HTML).unwrap();
    let refresh = host.dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Editor.Session.Assets.Refresh").with_argument(
            "options",
            EditorHostValue::from_json(serde_json::json!({ "mode": "ImportStale" })),
        ),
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
    assert!(session.attach_component_to_node(&canvas_id, "UICanvas").is_success());
    assert!(
        session
            .set_node_component_field(&canvas_id, "UICanvas", "Document", &hud_asset_id)
            .is_success()
    );
    session
}

fn capture_over_backend<B: PlayModeBackend + Send + 'static>(
    project_dir: &std::path::Path,
    backend: B,
) -> UICanvasInspection {
    let host = EditorHost::new();
    let mut session = setup_ui_project(project_dir);
    session.install_play_backend(backend).unwrap();

    let mut ui_session = UIInspectionSession::new();
    assert!(matches!(
        ui_session.refresh(&mut session),
        Err(InspectionUnavailable::NoSession)
    ));

    session.enter_play_mode().unwrap();
    session.pause_play_mode().unwrap();

    ui_session.select_element(None, Some("badge-btn".into()));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        session.step_play_mode(1).unwrap();
        ui_session.refresh(&mut session).unwrap();
        if ui_session.active_canvas().is_some() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "mounted UI canvas never appeared; console={:#?}, frame={:?}",
            session.snapshot().console_entries,
            session.play_frame(),
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let canvas = ui_session.active_canvas().expect("mounted UI canvas").clone();

    let route_reply = host.dispatch(
        &mut session,
        EditorHostRequest::new(EDITOR_SESSION_LIVE_DEBUGGER_INSPECT).with_argument("elementId", "badge-btn".into()),
    );
    assert!(route_reply.is_success(), "{route_reply:?}");
    let route_json = serde_json::to_value(route_reply.value.unwrap()).unwrap();
    assert_eq!(route_json["status"], "ok");
    assert_eq!(route_json["canvases"].as_array().unwrap().len(), 1);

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
    assert!(model.tree_rows().iter().any(|r| r.label.contains("#badge [badge-btn]")));

    let direct = session
        .inspect_ui_play(&UIInspectionQuery::default())
        .expect("direct inspect_ui_play succeeds");
    assert_eq!(direct.canvases.len(), 1);

    session.exit_play_mode().unwrap();
    assert!(matches!(
        ui_session.refresh(&mut session),
        Err(InspectionUnavailable::NoSession)
    ));
    canvas
}

fn normalized_summary(canvas: &UICanvasInspection) -> Value {
    let elements: Vec<Value> = canvas
        .elements
        .iter()
        .map(|el| {
            serde_json::json!({
                "node_index": el.node_index,
                "authored_id": el.authored_id,
                "id_attr": el.id_attr,
                "tag": el.tag,
                "classes": el.classes,
                "parent_node": el.parent_node,
                "children": el.children,
                "layout_rect": el.layout_rect,
                "content_rect": el.content_rect,
                "clip_rect": el.clip_rect,
                "visible": el.visible,
                "display_none": el.display_none,
                "interactive": el.interactive,
                "disabled": el.disabled,
                "text_preview": el.text_preview,
                "computed_styles": el.computed_styles,
            })
        })
        .collect();
    serde_json::json!({
        "render_mode": canvas.render_mode,
        "scale_mode": canvas.scale_mode,
        "sort_layer": canvas.sort_layer,
        "sort_order": canvas.sort_order,
        "has_document_asset": canvas.document_asset.is_some(),
        "reference_resolution": canvas.reference_resolution,
        "elements": elements,
        "selected_computed_styles": canvas.selected_computed_styles.as_ref().map(|detail| {
            assert!(detail.element_id.slot >= 1 && detail.element_id.generation >= 1);
            serde_json::json!({
                "node_index": detail.node_index,
                "entries": detail.entries,
            })
        }),
    })
}

#[test]
fn runtime_play_debugger_inspects_live_ui_tree_and_styles() {
    crate::initialize_editor_registry();
    let _ = acacia_ui::inspection::ui_inspection_provider();
    let temp = tempfile::tempdir().unwrap();
    let canvas = capture_over_backend(
        &temp.path().join("runtime-ui-debugger"),
        SendRuntimePlayBackend::new(|| RuntimePlayBackend::new(&["acacia-ui"])),
    );
    let badge = canvas
        .elements
        .iter()
        .find(|el| el.id_attr.as_deref() == Some("badge"))
        .unwrap();
    assert_eq!(badge.text_preview.as_deref(), Some("Ready"));
    assert!(badge.interactive);
    assert!(
        canvas
            .selected_computed_styles
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .any(|e| e.property == "color" && e.value == "#00e0aa")
    );
}

#[test]
fn runtime_and_ipc_play_child_ui_inspection_share_full_transport_parity() {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use acacia_editor_play::ipc_backend::IpcPlayBackend;

    crate::initialize_editor_registry();
    let _ = acacia_ui::inspection::ui_inspection_provider();
    let play_child = std::env::var_os("ACACIA_PLAY_CHILD_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/acacia-dev/play-child-fixture/debug/acacia-play-child")
        });
    assert!(play_child.is_file(), "stage the compiled play child at {play_child:?}");

    let runtime_temp = tempfile::tempdir().unwrap();
    let ipc_temp = tempfile::tempdir().unwrap();

    let runtime_canvas = capture_over_backend(
        &runtime_temp.path().join("runtime-ui"),
        SendRuntimePlayBackend::new(|| RuntimePlayBackend::new(&["acacia-ui"])),
    );
    let ipc_backend =
        IpcPlayBackend::spawn_with_timeout(&play_child, Duration::from_secs(120)).expect("spawn compiled play child");
    let ipc_canvas = capture_over_backend(&ipc_temp.path().join("ipc-ui"), ipc_backend);

    assert_eq!(
        normalized_summary(&runtime_canvas),
        normalized_summary(&ipc_canvas),
        "in-process RuntimePlayBackend and out-of-process IpcPlayBackend must report identical UI inspection snapshots"
    );
}
