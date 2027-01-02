use super::*;
use acacia_graph_editor::frame::GraphSessionHandle;
use acacia_graph_editor::session::GraphEditing;
use acacia_ui_mount::engine::UICanvasDocumentHandle;

const SOURCE: &str = "22222222-2222-4222-8222-222222222222";
const RICH: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../acacia-graph/tests/fixtures/rich.acaciadata"
));

#[path = "graph/menus.rs"]
mod context_menus;
#[path = "graph/controls.rs"]
mod controls;
#[path = "graph/editing.rs"]
mod editing;
#[path = "graph/fields.rs"]
mod fields;
#[path = "graph/hierarchy.rs"]
mod hierarchy;
#[path = "graph/live.rs"]
mod live;
#[path = "graph/navigation.rs"]
mod navigation;
#[path = "graph/parity.rs"]
mod parity;
#[path = "graph/preview.rs"]
mod preview;
#[path = "graph/sourced.rs"]
mod sourced;
#[path = "graph/zoom.rs"]
mod zoom;

fn project_fixture() -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    std::path::PathBuf,
) {
    project_fixture_source(RICH)
}

fn project_fixture_source(
    bytes: &[u8],
) -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    std::path::PathBuf,
) {
    project_fixture_packages(bytes, &["acacia-graph"])
}

fn project_fixture_packages(
    bytes: &[u8],
    packages: &[&str],
) -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    std::path::PathBuf,
) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("graph");
    acacia_editor::session::EditorSession::create_project(&root, None).unwrap();
    let manifest_path = root.join("graph.acaprj");
    let mut manifest = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    for package in packages {
        manifest["engine"]["packages"]["enabled"]
            .as_array_mut()
            .unwrap()
            .push(*package);
    }
    std::fs::write(manifest_path, manifest.to_string()).unwrap();
    let (_, mut session) = acacia_editor_host::project_init::open_project(&root).unwrap();
    let source = root.join("assets/graphs/example.acaciadata");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, bytes).unwrap();
    let registered = session.register_asset("assets/graphs/example.acaciadata");
    assert!(registered.is_success(), "{registered:?}");
    let asset = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/graphs/example.acaciadata")
        .unwrap()
        .id
        .clone();
    assert!(session.select_asset(&asset).is_success());
    assert!(session.graphs().graph_snapshot().is_some());
    session.graphs_mut().set_graph_viewport([-200.0, -200.0], 1.0);
    let (mut app, thread, entity) = service_fixture_with(session);
    asset_preview::show(&mut app, "viewport", "graph");
    run_until_idle(&mut app);
    (temp, app, thread, entity, source)
}

fn item(app: &App, entity: acacia_core::Entity, collection: &str, key: &str, local: &str) -> acacia_core::Entity {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            &app.world,
            document.element_handle(&app.world, collection).unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(key.into()),
            local,
        )
        .unwrap()
}

/// The laid-out thumb of the graph property slider of item `key`,
/// as `[x, y, width, height]`.
fn slider_thumb(app: &App, entity: acacia_core::Entity, key: &str) -> [f32; 4] {
    let slider = item(app, entity, "graph-items", key, "graph-property-slider");
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let node = document.resolve(&app.world, slider).unwrap();
    let thumb = acacia_ui_mount::systems::controls::slider_thumb_rect(&app.world, document, node).unwrap();
    [thumb.x(), thumb.y(), thumb.width(), thumb.height()]
}

fn slider_thumb_center(app: &App, entity: acacia_core::Entity, key: &str) -> [f32; 2] {
    let [x, y, width, height] = slider_thumb(app, entity, key);
    [x + width / 2.0, y + height / 2.0]
}

fn rect(app: &App, entity: acacia_core::Entity, element: acacia_core::Entity) -> [f32; 4] {
    let store = app.world.resource::<UIDocumentStore>();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, store.get(entity).unwrap(), element).unwrap();
    [rect.x, rect.y, rect.width.get(), rect.height.get()]
}

/// Presses an empty spot of the canvas, which takes focus as Slint's canvas
/// scope does, and returns the canvas.
fn focus_canvas(app: &mut App, entity: acacia_core::Entity) -> acacia_core::Entity {
    let (canvas, point) = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let canvas = document.element_handle(&app.world, "graph-canvas").unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, canvas).unwrap();
        (canvas, [rect.x + rect.width.get() - 30.0, rect.y + 35.0])
    };
    click_at(app, point);
    canvas
}

#[test]
fn graph_projects_authored_controls_paths_and_minimap_without_editing_source() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    let source_node = item(&app, entity, "graph-items", &format!("node:{SOURCE}"), "graph-node");
    let property = item(
        &app,
        entity,
        "graph-items",
        &format!("property:{SOURCE}:factor"),
        "graph-property-value",
    );
    let wire = item(
        &app,
        entity,
        "graph-wires",
        "66666666-6666-4666-8666-666666666666",
        "graph-wire",
    );
    let minimap = item(&app, entity, "graph-minimap-nodes", SOURCE, "graph-minimap-node");
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, document, property).as_deref(),
            Ok("0.5")
        );
        let slider = item(
            &app,
            entity,
            "graph-items",
            &format!("property:{SOURCE}:factor"),
            "graph-property-slider",
        );
        for element in [source_node, slider, wire, minimap] {
            assert!(!acacia_ui_mount::presentation_hidden(&app.world, document, element).unwrap());
        }
        let canvas = acacia_ui_mount::presentation_element_rect(
            &app.world,
            document,
            document.element_handle(&app.world, "graph-canvas").unwrap(),
        )
        .unwrap();
        let node = acacia_ui_mount::presentation_element_rect(&app.world, document, source_node).unwrap();
        assert!((node.x - canvas.x - 50.0).abs() < 2.0, "{node:?}, {canvas:?}");
        assert!((node.width.get() - 216.0).abs() < 2.0, "{node:?}");
        let map = acacia_ui_mount::presentation_element_rect(&app.world, document, minimap).unwrap();
        assert!(map.width.get() > 0.0 && map.width.get() < 160.0);
    }
    thread
        .handle()
        .with_session(|session| session.graphs_mut().set_graph_viewport([-200.0, -200.0], 0.5))
        .unwrap();
    run_until_idle(&mut app);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let node = acacia_ui_mount::presentation_element_rect(&app.world, document, source_node).unwrap();
        assert!((node.width.get() - 108.0).abs() < 2.0, "{node:?}");
    }
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_controls_rebind_after_document_reload() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    let handle = app
        .world
        .get_component::<UICanvas>(entity)
        .unwrap()
        .document_id_handle()
        .clone();
    assert!(acacia_loader::engine::handle_reload_with(&handle, edited_document()));
    app.world
        .send_event(acacia_loader::AssetEvent::Reloaded { id: handle.id() });
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    let property = item(
        &app,
        entity,
        "graph-items",
        &format!("property:{SOURCE}:factor"),
        "graph-property-value",
    );
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_text(&app.world, document, property).as_deref(),
        Ok("0.5")
    );
    assert_eq!(std::fs::read(&source).unwrap(), before);
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_queries_publish_only_origin_compensation_and_discard_stale_previews() {
    let (_temp, mut app, thread, _entity, source) = project_fixture();
    let handle = thread.handle();
    let version = handle.version();
    let frame = handle
        .graph_frame(None, None, None, false, false)
        .unwrap()
        .panel
        .unwrap()
        .unwrap();
    assert_eq!(handle.version(), version);
    handle
        .command(|session| session.graphs_mut().move_graph_node(SOURCE, -1000.0, -1000.0).0)
        .unwrap();
    let after = std::fs::read(&source).unwrap();
    let version = handle.version();
    let current = handle
        .graph_frame(
            None,
            Some(acacia_graph_editor::frame::GraphNodePreview {
                asset: frame.asset,
                revision: frame.revision,
                node: SOURCE.into(),
                position: [100.0, 100.0],
            }),
            None,
            false,
            false,
        )
        .unwrap()
        .panel
        .unwrap()
        .unwrap();
    assert_eq!(handle.version(), version + 1);
    assert_ne!(current.projection.origin, frame.projection.origin);
    let projected = current
        .projection
        .nodes
        .iter()
        .find(|node| node.id.to_string() == SOURCE)
        .unwrap();
    assert_eq!(projected.rect.x(), current.projection.origin[0] - 1000.0);
    let version = handle.version();
    handle.graph_frame(None, None, None, false, false).unwrap();
    assert_eq!(handle.version(), version);
    assert_eq!(std::fs::read(&source).unwrap(), after);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
