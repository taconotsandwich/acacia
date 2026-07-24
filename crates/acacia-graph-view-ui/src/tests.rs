use acacia_core::{AssetId, ComponentTypeId};
use acacia_ecs::World;
use acacia_graph_view::{
    decode_graph_view_asset, GraphView, GraphViewDiagnosticSeverity, GraphViewElementId,
    GraphViewExecutionStatus, GraphViewNodeId, GraphViewRuntimeDiagnostic, GraphViewSelectionMode,
    GraphViewTelemetry,
};
use acacia_loader::Handle;
use acacia_node::NodeComponentRegistry;
use acacia_ui::{
    document_loader::parse_ui_document_with_diagnostics, systems::ui_canvas_sync_system,
    CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UiDocumentStore, UiEvent,
    UiEventQueue, UiEventType,
};
use uuid::Uuid;

use crate::{
    graph_view_ui_system, project_graph_view, register_graph_view_descriptor, GraphViewUi,
    GraphViewUiBundle,
};

const NODE_A: u128 = 2;
const NODE_B: u128 = 3;
const PORT_A: u128 = 4;
const PORT_B: u128 = 5;
const EDGE: u128 = 6;
const VARIABLE: u128 = 7;
const GROUP: u128 = 8;
const NOTE: u128 = 9;

#[test]
fn projection_is_supported_html_with_escaped_content_and_stable_ids() {
    let asset = fixture_asset();
    let node = GraphViewElementId::Node(GraphViewNodeId::from_uuid(Uuid::from_u128(NODE_A)));
    let mut state = acacia_graph_view::GraphViewState::default();
    state
        .select(&asset, node, GraphViewSelectionMode::Replace)
        .unwrap();
    state.set_hovered(&asset, Some(node)).unwrap();
    state.set_pan([12.0, 18.0]).unwrap();
    state.set_zoom(1.5).unwrap();
    let diagnostic = GraphViewRuntimeDiagnostic::new(
        GraphViewDiagnosticSeverity::Warning,
        "Warn <strong id=\"injected-diagnostic\">unsafe</strong>",
    )
    .unwrap();
    let telemetry = GraphViewTelemetry::new(GraphViewExecutionStatus::Running)
        .with_progress(0.5)
        .unwrap()
        .with_activity(0.75)
        .unwrap()
        .with_value_preview("<img id=\"injected-preview\">")
        .unwrap()
        .with_diagnostic(diagnostic)
        .with_accent_color([0.25, 0.5, 0.75, 1.0])
        .unwrap();
    state.set_telemetry(&asset, node, telemetry).unwrap();

    let projection = project_graph_view(&asset, &state);
    let (_, diagnostics) = parse_ui_document_with_diagnostics(projection.markup());
    assert!(
        diagnostics.is_empty(),
        "generated runtime CSS must be fully supported: {diagnostics:#?}"
    );
    assert!(!projection.markup().contains("<script"));
    assert!(!projection.markup().contains("<img"));
    assert!(!projection.markup().contains("injected-diagnostic\">"));
    assert!(projection
        .markup()
        .contains("&lt;script id=&quot;injected&quot;&gt;"));
    assert!(projection.markup().contains("is-selected is-hovered"));
    assert!(projection
        .markup()
        .contains("telemetry-running diagnostic-warning"));
    assert!(projection.markup().contains("left:42.000px"));

    let document = projection.document();
    let expected = [
        format!("graph-node-{}", Uuid::from_u128(NODE_A)),
        format!("graph-port-{}", Uuid::from_u128(PORT_A)),
        format!("graph-edge-{}", Uuid::from_u128(EDGE)),
        format!("graph-variable-{}", Uuid::from_u128(VARIABLE)),
        format!("graph-group-{}", Uuid::from_u128(GROUP)),
        format!("graph-note-{}", Uuid::from_u128(NOTE)),
    ];
    for stable_id in expected {
        let index = document
            .dom
            .query_selector(&format!("#{stable_id}"))
            .unwrap_or_else(|| panic!("missing stable DOM id {stable_id}"));
        assert!(
            document
                .dom
                .node(index)
                .attribute("data-graph-element-id")
                .is_some(),
            "stable graph DOM nodes expose their baked id"
        );
    }
    assert!(document.dom.query_selector("#injected").is_none());
    assert!(document
        .dom
        .query_selector("#injected-diagnostic")
        .is_none());
}

#[test]
fn bundle_mounts_visible_dom_and_click_changes_only_transient_selection() {
    let asset = fixture_asset();
    let asset_handle = loaded_asset_handle(asset);
    let mut world = graph_ui_world();
    let bundle = GraphViewUiBundle::new(asset_handle, overlay_canvas());
    let entity = bundle.spawn(&mut world);

    graph_view_ui_system(&mut world);
    ui_canvas_sync_system(&mut world);
    let node_dom_index = {
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).expect("generated document is mounted");
        state
            .dom
            .query_selector(&format!("#graph-node-{}", Uuid::from_u128(NODE_A)))
            .expect("node is visible in mounted DOM")
    };
    world.resource_mut::<UiEventQueue>().push(UiEvent {
        event_type: UiEventType::Click,
        canvas: entity,
        dom_index: node_dom_index,
        position: [1.0, 1.0],
        delta: [0.0, 0.0],
        button: 0,
    });
    world.resource_mut::<UiEventQueue>().push(UiEvent {
        event_type: UiEventType::Scroll,
        canvas: entity,
        dom_index: node_dom_index,
        position: [1.0, 1.0],
        delta: [7.0, -120.0],
        button: 0,
    });

    graph_view_ui_system(&mut world);

    let graph = world.get_component::<GraphView>(entity).unwrap();
    let selected = graph.state().selection().collect::<Vec<_>>();
    assert_eq!(
        selected,
        vec![GraphViewElementId::Node(GraphViewNodeId::from_uuid(
            Uuid::from_u128(NODE_A)
        ))]
    );
    assert!(graph.state().zoom() > 1.0);
    assert_eq!(graph.state().pan()[0], -7.0);
    assert_eq!(graph.asset().get().unwrap().nodes().len(), 2);
}

#[test]
fn authored_scene_descriptor_restores_asset_and_surface_without_view_state() {
    let mut world = World::new();
    world.register_component::<GraphView>("GraphView");
    world.register_component::<GraphViewUi>("GraphViewUi");
    let mut registry = NodeComponentRegistry::new();
    register_graph_view_descriptor(&mut registry);
    let descriptor = registry.get_by_name("GraphView").unwrap();
    assert_eq!(descriptor.type_id, ComponentTypeId::of::<GraphView>());
    assert_eq!(descriptor.requires, vec!["UICanvas"]);

    let entity = world.spawn();
    let asset_id = AssetId::new();
    let value = acacia_binary::Value::Table(acacia_binary::Table::from_iter([
        (
            "Asset".to_owned(),
            acacia_binary::Value::String(asset_id.to_string()),
        ),
        (
            "Interactive".to_owned(),
            acacia_binary::Value::Boolean(false),
        ),
    ]));
    (descriptor.deserialize_fn)(&mut world, entity, &value).unwrap();

    assert_eq!(
        world
            .get_component::<GraphView>(entity)
            .unwrap()
            .asset()
            .id(),
        asset_id
    );
    assert!(!world
        .get_component::<GraphViewUi>(entity)
        .unwrap()
        .interactive());
    let serialized = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .unwrap();
    assert_eq!(
        serialized["Asset"].as_str(),
        Some(asset_id.to_string().as_str())
    );
    assert_eq!(serialized["Interactive"].as_bool(), Some(false));
}

fn graph_ui_world() -> World {
    let mut world = World::new();
    world.register_component::<GraphView>("GraphView");
    world.register_component::<GraphViewUi>("GraphViewUi");
    world.register_component::<UICanvas>("UICanvas");
    world.insert_resource(UiDocumentStore::new());
    world.insert_resource(UiEventQueue::new());
    world
}

fn loaded_asset_handle(
    asset: acacia_graph_view::GraphViewAsset,
) -> Handle<acacia_graph_view::GraphViewAsset> {
    let handle = Handle::new(AssetId::new());
    assert!(handle.set_loading());
    assert!(handle.set_loaded(asset));
    handle
}

fn overlay_canvas() -> UICanvas {
    UICanvas {
        document: Handle::new(AssetId::NIL),
        mode: RenderMode::ScreenSpaceOverlay,
        scale_mode: CanvasScaleMode::ConstantPixelSize,
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_order: 0,
        target_camera: None,
        world_placement: None,
        reference_resolution: [960.0, 540.0],
        screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: false,
        face_camera: false,
    }
}

fn fixture_asset() -> acacia_graph_view::GraphViewAsset {
    decode_graph_view_asset(&fixture_bytes()).expect("fixture GraphView binary is valid")
}

fn fixture_bytes() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&acacia_graph_view::GRAPH_VIEW_BINARY_MAGIC);
    u16_value(&mut bytes, acacia_graph_view::GRAPH_VIEW_BINARY_VERSION);
    u16_value(&mut bytes, 0);
    uuid(&mut bytes, 1);
    descriptor(&mut bytes, "test.runtime", "Runtime Graph");
    u32_value(&mut bytes, 1);
    string(&mut bytes, "Gameplay <Graph>");

    u32_value(&mut bytes, 2);
    node(
        &mut bytes,
        NODE_A,
        "test.source",
        "Compute <script id=\"injected\">bad</script> & \"x\"",
        [20.0, 30.0],
        [180.0, 110.0],
        PORT_A,
        true,
    );
    node(
        &mut bytes,
        NODE_B,
        "test.target",
        "Output",
        [320.0, 90.0],
        [170.0, 100.0],
        PORT_B,
        false,
    );

    u32_value(&mut bytes, 1);
    uuid(&mut bytes, EDGE);
    descriptor(&mut bytes, "test.edge", "Flow");
    uuid(&mut bytes, NODE_A);
    optional_uuid(&mut bytes, Some(PORT_A));
    uuid(&mut bytes, NODE_B);
    optional_uuid(&mut bytes, Some(PORT_B));
    bytes.push(0);

    u32_value(&mut bytes, 1);
    uuid(&mut bytes, VARIABLE);
    string(&mut bytes, "Speed");
    descriptor(&mut bytes, "type.float", "Float");
    bytes.push(1);
    i32_value(&mut bytes, 0);
    optional_string(&mut bytes, Some("1.0"));

    u32_value(&mut bytes, 1);
    uuid(&mut bytes, GROUP);
    string(&mut bytes, "Main Group");
    vec4(&mut bytes, [10.0, 10.0, 500.0, 210.0]);
    u32_value(&mut bytes, 2);
    uuid(&mut bytes, NODE_A);
    uuid(&mut bytes, NODE_B);

    u32_value(&mut bytes, 1);
    uuid(&mut bytes, NOTE);
    optional_string(&mut bytes, Some("Runtime note"));
    string(&mut bytes, "Safe <b id=\"injected-note\">text</b>");
    vec2(&mut bytes, [50.0, 240.0]);
    vec2(&mut bytes, [190.0, 80.0]);
    bytes
}

#[allow(clippy::too_many_arguments)]
fn node(
    bytes: &mut Vec<u8>,
    id: u128,
    key: &str,
    label: &str,
    position: [f32; 2],
    size: [f32; 2],
    port_id: u128,
    output: bool,
) {
    uuid(bytes, id);
    descriptor(bytes, key, label);
    string(bytes, "Test");
    bytes.push(0);
    optional_string(bytes, Some("A safe summary"));
    vec2(bytes, position);
    vec2(bytes, size);
    optional_uuid(bytes, None);
    u32_value(bytes, 1);
    uuid(bytes, port_id);
    descriptor(
        bytes,
        if output { "out" } else { "in" },
        if output { "Out" } else { "In" },
    );
    descriptor(bytes, "type.float", "Float");
    bytes.push(u8::from(output));
    bytes.push(2);
    i32_value(bytes, 0);
    optional_string(bytes, Some("0.0"));
}

fn descriptor(bytes: &mut Vec<u8>, key: &str, label: &str) {
    string(bytes, key);
    string(bytes, label);
    bytes.push(0);
}

fn optional_string(bytes: &mut Vec<u8>, value: Option<&str>) {
    match value {
        None => bytes.push(0),
        Some(value) => {
            bytes.push(1);
            string(bytes, value);
        }
    }
}

fn optional_uuid(bytes: &mut Vec<u8>, value: Option<u128>) {
    match value {
        None => bytes.push(0),
        Some(value) => {
            bytes.push(1);
            uuid(bytes, value);
        }
    }
}

fn string(bytes: &mut Vec<u8>, value: &str) {
    u32_value(bytes, value.len() as u32);
    bytes.extend_from_slice(value.as_bytes());
}

fn uuid(bytes: &mut Vec<u8>, value: u128) {
    bytes.extend_from_slice(Uuid::from_u128(value).as_bytes());
}

fn vec2(bytes: &mut Vec<u8>, value: [f32; 2]) {
    f32_value(bytes, value[0]);
    f32_value(bytes, value[1]);
}

fn vec4(bytes: &mut Vec<u8>, value: [f32; 4]) {
    for value in value {
        f32_value(bytes, value);
    }
}

fn f32_value(bytes: &mut Vec<u8>, value: f32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn i32_value(bytes: &mut Vec<u8>, value: i32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn u32_value(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn u16_value(bytes: &mut Vec<u8>, value: u16) {
    bytes.extend_from_slice(&value.to_le_bytes());
}
