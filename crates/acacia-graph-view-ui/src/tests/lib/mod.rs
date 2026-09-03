use acacia_core::{Asset, AssetId, ComponentTypeId};
use acacia_ecs::World;
use acacia_graph_view::{
    decode_graph_view_asset, GraphView, GraphViewDiagnosticSeverity, GraphViewElementId,
    GraphViewExecutionStatus, GraphViewNodeId, GraphViewPortCapacity, GraphViewPortDirection,
    GraphViewRuntimeDiagnostic, GraphViewSelectionMode, GraphViewTelemetry, GraphViewVariableScope,
    GraphViewer, RawGraphView, RawGraphViewDescriptor, RawGraphViewEdge, RawGraphViewEndpoint,
    RawGraphViewGroup, RawGraphViewNode, RawGraphViewNote, RawGraphViewPort, RawGraphViewVariable,
};
use acacia_loader::Handle;
use acacia_node::NodeComponentRegistry;
use acacia_ui::{
    systems::ui_canvas_sync_system, CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas,
    UiActionKind, UiActionModifiers, UiActionPayload, UiActionPayloadData, UiActionScroll,
    UiActionStream, UiDocumentStore, UiElementId, UiPointerButton, UiPointerButtons,
    UiPointerFacts, UiPointerId, UiPointerType, UiUnitScalar,
};
use acacia_ui_style::{parse_stylesheet_with_diagnostics, CssProperty, LengthPercentageAuto};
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
fn the_fixed_stylesheet_uses_only_supported_properties() {
    let (stylesheet, diagnostics) =
        parse_stylesheet_with_diagnostics(crate::projection::style::GRAPH_VIEW_CSS);
    assert!(
        diagnostics.is_empty(),
        "the graph view stylesheet must be fully supported: {diagnostics:#?}"
    );
    assert!(!stylesheet.rules.is_empty());
}

#[test]
fn projection_carries_asset_text_as_content_and_keeps_stable_ids() {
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
    let document = projection.document();

    // Asset strings are content, never structure: the tag vocabulary is the
    // one this crate writes, and an asset cannot add to it.
    for dom_node in &document.dom.nodes {
        assert!(
            !matches!(dom_node.tag.as_str(), "script" | "img"),
            "asset text never becomes an element: {}",
            dom_node.tag
        );
    }
    assert!(document.dom.query_selector("#injected").is_none());
    assert!(document
        .dom
        .query_selector("#injected-diagnostic")
        .is_none());
    assert!(document.dom.query_selector("#injected-preview").is_none());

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

    let node_index = document
        .dom
        .query_selector(&format!("#graph-node-{}", Uuid::from_u128(NODE_A)))
        .expect("the selected node is projected");
    let projected_node = document.dom.node(node_index);
    assert_eq!(
        projected_node.classes,
        vec![
            "graph-node".to_owned(),
            "is-selected".to_owned(),
            "is-hovered".to_owned(),
            "has-telemetry".to_owned(),
            "telemetry-running".to_owned(),
            "diagnostic-warning".to_owned(),
        ]
    );
    assert!(projected_node.inline_style.iter().any(|declaration| {
        declaration.parsed() == Some(&CssProperty::Left(LengthPercentageAuto::Px(42.0)))
    }));

    // The node label reaches the document verbatim, as text.
    let header = document
        .dom
        .element_children(node_index)
        .find(|child| document.dom.node(*child).tag == "header")
        .expect("every node has a header");
    let label = document
        .dom
        .element_children(header)
        .next()
        .expect("the header opens with its label");
    assert_eq!(
        document.dom.direct_text_content(label).as_deref(),
        Some("Compute <script id=\"injected\">bad</script> & \"x\"")
    );

    let stylesheet = document
        .stylesheets
        .first()
        .expect("the projection carries the fixed stylesheet");
    assert!(!stylesheet.rules.is_empty());
    assert!(document.packages.is_empty());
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
            .dom()
            .query_selector(&format!("#graph-node-{}", Uuid::from_u128(NODE_A)))
            .expect("node is visible in mounted DOM")
    };
    let stream = world.resource_mut::<UiActionStream>();
    assert!(stream.push(
        entity,
        node_dom_index,
        UiElementId::NONE,
        0,
        UiActionKind::Click,
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Pointer(pointer_facts())),
    ));
    assert!(stream.push(
        entity,
        node_dom_index,
        UiElementId::NONE,
        0,
        UiActionKind::Scroll,
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Scroll(UiActionScroll {
            delta_x: 7.0,
            delta_y: -120.0,
        })),
    ));

    graph_view_ui_system(&mut world);

    let graph = world.get_component::<GraphViewer>(entity).unwrap();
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
    world.register_component::<GraphViewer>("GraphViewer");
    world.register_component::<GraphViewUi>("GraphViewUi");
    let mut registry = NodeComponentRegistry::new();
    register_graph_view_descriptor(&mut registry);
    let descriptor = registry.get_by_name("GraphViewer").unwrap();
    assert_eq!(descriptor.type_id, ComponentTypeId::of::<GraphViewer>());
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
            .get_component::<GraphViewer>(entity)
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
    world.register_component::<GraphViewer>("GraphViewer");
    world.register_component::<GraphViewUi>("GraphViewUi");
    world.register_component::<UICanvas>("UICanvas");
    world.insert_resource(UiDocumentStore::new());
    world.insert_resource(UiActionStream::new());
    world
}

fn loaded_asset_handle(
    asset: acacia_graph_view::GraphView,
) -> Handle<acacia_graph_view::GraphView> {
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

fn fixture_asset() -> acacia_graph_view::GraphView {
    let payload = RawGraphView {
        graph_id: Uuid::from_u128(1).into_bytes(),
        domain: RawGraphViewDescriptor {
            key: "test.runtime".to_owned(),
            label: "Runtime Graph".to_owned(),
            color: None,
        },
        domain_version: 1,
        title: "Gameplay <Graph>".to_owned(),
        nodes: vec![
            RawGraphViewNode {
                id: Uuid::from_u128(NODE_A).into_bytes(),
                descriptor: RawGraphViewDescriptor {
                    key: "test.source".to_owned(),
                    label: "Compute <script id=\"injected\">bad</script> & \"x\"".to_owned(),
                    color: None,
                },
                category: "Test".to_owned(),
                icon: None,
                summary: Some("A safe summary".to_owned()),
                position: [20.0, 30.0],
                size: [180.0, 110.0],
                parent: None,
                ports: vec![RawGraphViewPort {
                    id: Uuid::from_u128(PORT_A).into_bytes(),
                    descriptor: RawGraphViewDescriptor {
                        key: "out".to_owned(),
                        label: "Out".to_owned(),
                        color: None,
                    },
                    data_type: RawGraphViewDescriptor {
                        key: "type.float".to_owned(),
                        label: "Float".to_owned(),
                        color: None,
                    },
                    direction: GraphViewPortDirection::Output,
                    capacity: GraphViewPortCapacity::Multi,
                    order: 0,
                    value_preview: Some("0.0".to_owned()),
                }],
            },
            RawGraphViewNode {
                id: Uuid::from_u128(NODE_B).into_bytes(),
                descriptor: RawGraphViewDescriptor {
                    key: "test.target".to_owned(),
                    label: "Output".to_owned(),
                    color: None,
                },
                category: "Test".to_owned(),
                icon: None,
                summary: Some("A safe summary".to_owned()),
                position: [320.0, 90.0],
                size: [170.0, 100.0],
                parent: None,
                ports: vec![RawGraphViewPort {
                    id: Uuid::from_u128(PORT_B).into_bytes(),
                    descriptor: RawGraphViewDescriptor {
                        key: "in".to_owned(),
                        label: "In".to_owned(),
                        color: None,
                    },
                    data_type: RawGraphViewDescriptor {
                        key: "type.float".to_owned(),
                        label: "Float".to_owned(),
                        color: None,
                    },
                    direction: GraphViewPortDirection::Input,
                    capacity: GraphViewPortCapacity::Multi,
                    order: 0,
                    value_preview: Some("0.0".to_owned()),
                }],
            },
        ],
        edges: vec![RawGraphViewEdge {
            id: Uuid::from_u128(EDGE).into_bytes(),
            descriptor: RawGraphViewDescriptor {
                key: "test.edge".to_owned(),
                label: "Flow".to_owned(),
                color: None,
            },
            from: RawGraphViewEndpoint {
                node: Uuid::from_u128(NODE_A).into_bytes(),
                port: Some(Uuid::from_u128(PORT_A).into_bytes()),
            },
            to: RawGraphViewEndpoint {
                node: Uuid::from_u128(NODE_B).into_bytes(),
                port: Some(Uuid::from_u128(PORT_B).into_bytes()),
            },
            order: None,
        }],
        variables: vec![RawGraphViewVariable {
            id: Uuid::from_u128(VARIABLE).into_bytes(),
            name: "Speed".to_owned(),
            data_type: RawGraphViewDescriptor {
                key: "type.float".to_owned(),
                label: "Float".to_owned(),
                color: None,
            },
            scope: GraphViewVariableScope::Input,
            order: 0,
            value_preview: Some("1.0".to_owned()),
        }],
        groups: vec![RawGraphViewGroup {
            id: Uuid::from_u128(GROUP).into_bytes(),
            title: "Main Group".to_owned(),
            bounds: [10.0, 10.0, 500.0, 210.0],
            members: vec![
                Uuid::from_u128(NODE_A).into_bytes(),
                Uuid::from_u128(NODE_B).into_bytes(),
            ],
        }],
        notes: vec![RawGraphViewNote {
            id: Uuid::from_u128(NOTE).into_bytes(),
            title: Some("Runtime note".to_owned()),
            text: "Safe <b id=\"injected-note\">text</b>".to_owned(),
            position: [50.0, 240.0],
            size: [190.0, 80.0],
        }],
    };
    let bytes = acacia_binary::typed_payload::encode(GraphView::TYPE_NAME, &payload);
    decode_graph_view_asset(&bytes).expect("fixture GraphView payload is valid")
}

/// A left-button click at the canvas origin, the only pointer facts these
/// projection tests need.
fn pointer_facts() -> UiPointerFacts {
    UiPointerFacts {
        pointer: UiPointerId::new(1),
        pointer_type: UiPointerType::Mouse,
        button: UiPointerButton::Primary,
        buttons: UiPointerButtons::EMPTY,
        window_x: 1.0,
        window_y: 1.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: UiUnitScalar::ZERO,
    }
}
