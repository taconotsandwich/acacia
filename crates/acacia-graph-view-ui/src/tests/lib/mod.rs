use acacia_core::{Asset, AssetId, ComponentTypeId, DiagnosticSeverity, PortCapacity, PortDirection, VariableScope};
use acacia_ecs::World;
use acacia_graph_view::{
    GraphView, GraphViewElementId, GraphViewExecutionStatus, GraphViewNodeId, GraphViewRuntimeDiagnostic,
    GraphViewSelectionMode, GraphViewTelemetry, GraphViewer, RawGraphView, RawGraphViewDescriptor, RawGraphViewEdge,
    RawGraphViewEndpoint, RawGraphViewGroup, RawGraphViewNode, RawGraphViewNote, RawGraphViewPort,
    RawGraphViewVariable, decode_graph_view_asset,
};
use acacia_loader::Handle;
use acacia_node::NodeComponentRegistry;
use acacia_ui_style::LengthPercentageAuto;
use uuid::Uuid;
use {
    acacia_ui_api::{
        UIActionModifiers, UIActionPayload, UIActionPayloadData, UIActionScroll, UIEventId, UIEventPhase,
        UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType, UIUnitScalar,
    },
    acacia_ui_mount::{
        CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UIActionQueueExt, UICanvas, UIDocumentStore,
        systems::canvas_sync::ui_canvas_sync_system,
    },
};

use crate::{GraphViewUI, GraphViewUIBundle, graph_view_ui_system, project_graph_view, register_graph_view_descriptor};

const NODE_A: u128 = 2;
const NODE_B: u128 = 3;
const PORT_A: u128 = 4;
const PORT_B: u128 = 5;
const EDGE: u128 = 6;
const VARIABLE: u128 = 7;
const GROUP: u128 = 8;
const NOTE: u128 = 9;

#[test]
fn projection_carries_asset_text_as_content_and_keeps_stable_ids() {
    assert!(!crate::projection::document().rules().is_empty());
    let asset = fixture_asset();
    let node = GraphViewElementId::Node(GraphViewNodeId::from_uuid(Uuid::from_u128(NODE_A)));
    let mut state = acacia_graph_view::GraphViewState::default();
    state.select(&asset, node, GraphViewSelectionMode::Replace).unwrap();
    state.set_hovered(&asset, Some(node)).unwrap();
    state.set_pan([12.0, 18.0]).unwrap();
    state.set_zoom(1.5).unwrap();
    let diagnostic = GraphViewRuntimeDiagnostic::new(
        DiagnosticSeverity::Warning,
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
    let mut mounted =
        acacia_ui_mount::MountedUIInstance::new(std::sync::Arc::new(crate::projection::document().clone()), None);
    assert!(projection.apply(&mut mounted).unwrap());
    let identities = projection.identities(&mounted);
    assert_eq!(identities.len(), 8);
    for live in mounted.live_nodes() {
        assert!(!matches!(live.node().tag.as_str(), "script" | "img"));
    }
    let view = mounted.element_handle("elements").unwrap();
    let item = mounted
        .collection_item_handle(view, &crate::projection::key(node), "item")
        .unwrap();
    let index = mounted.resolve(item).unwrap();
    assert!(mounted.classes_at(index).iter().any(|class| class == "is-selected"));
    assert!(mounted.classes_at(index).iter().any(|class| class == "has-accent"));
    let mut style_world = graph_ui_world();
    let style_entity = style_world.spawn();
    style_world
        .resource_mut::<UIDocumentStore>()
        .insert(style_entity, mounted);
    acacia_ui_mount::systems::ui_style_resolution_system(&mut style_world);
    let mut mounted = style_world
        .resource_mut::<UIDocumentStore>()
        .remove(style_entity)
        .unwrap();
    assert_eq!(mounted.style(index).inset.left, LengthPercentageAuto::Px(42.0));
    let border = mounted.style(index).border_color.top;
    assert!((border.r - 0.25).abs() < 0.005 && (border.g - 0.5).abs() < 0.005 && (border.b - 0.75).abs() < 0.005);
    let label = mounted
        .collection_item_handle(view, &crate::projection::key(node), "label")
        .unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_text(&mounted, label).unwrap(),
        "Compute <script id=\"injected\">bad</script> & \"x\""
    );
    let generation = mounted.generation();
    let port = GraphViewElementId::Port(acacia_graph_view::GraphViewPortId::from_uuid(Uuid::from_u128(PORT_A)));
    let port = mounted
        .collection_item_handle(view, &crate::projection::key(port), "port")
        .unwrap();
    let focused = mounted.resolve(port).unwrap();
    mounted.focused_node = Some(focused);
    assert!(
        !projection.apply(&mut mounted).unwrap(),
        "an identical frame changes no presentation state"
    );
    state.set_pan([25.0, 18.0]).unwrap();
    let changed = project_graph_view(&asset, &state);
    assert!(changed.apply(&mut mounted).unwrap());
    assert_eq!(mounted.generation(), generation);
    assert_eq!(
        mounted.collection_item_handle(view, &crate::projection::key(node), "item"),
        Some(item)
    );
    assert_eq!(mounted.focused_node, Some(focused));
}

#[test]
fn bundle_mounts_visible_dom_and_click_changes_only_transient_selection() {
    let asset = fixture_asset();
    let asset_handle = loaded_asset_handle(asset);
    let mut world = graph_ui_world();
    let bundle = GraphViewUIBundle::new(asset_handle, overlay_canvas());
    let entity = bundle.spawn(&mut world);

    graph_view_ui_system(&mut world);
    ui_canvas_sync_system(&mut world);
    graph_view_ui_system(&mut world);
    let (node_dom_index, source) = {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).expect("generated document is mounted");
        let view = state.element_handle("elements").unwrap();
        let id = GraphViewElementId::Node(GraphViewNodeId::from_uuid(Uuid::from_u128(NODE_A)));
        let handle = state
            .collection_item_handle(view, &crate::projection::key(id), "item")
            .unwrap();
        (state.resolve(handle).unwrap(), handle)
    };
    let stream = world.resource_mut::<acacia_events::EngineEventQueue>();
    assert!(stream.push_ui_action(
        entity,
        acacia_ui_mount::UIActionSource {
            node: node_dom_index,
            element: source,
            ..Default::default()
        },
        0,
        UIEventId::Click.at(UIEventPhase::End),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Pointer(pointer_facts())),
    ));
    assert!(stream.push_ui_action(
        entity,
        acacia_ui_mount::UIActionSource {
            node: node_dom_index,
            element: source,
            ..Default::default()
        },
        0,
        UIEventId::Scroll.at(UIEventPhase::Update),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Scroll(UIActionScroll {
            delta_x: 7.0,
            delta_y: -120.0,
        })),
    ));

    graph_view_ui_system(&mut world);

    let graph = world.get_component::<GraphViewer>(entity).unwrap();
    let selected = graph.state().selection().collect::<Vec<_>>();
    assert_eq!(
        selected,
        vec![GraphViewElementId::Node(GraphViewNodeId::from_uuid(Uuid::from_u128(
            NODE_A
        )))]
    );
    assert!(graph.state().zoom() > 1.0);
    assert_eq!(graph.state().pan()[0], -7.0);
    assert_eq!(graph.asset().get().unwrap().nodes().len(), 2);
}

#[test]
fn stale_input_cannot_select_a_recycled_graph_record() {
    let mut world = graph_ui_world();
    let asset = loaded_asset_handle(fixture_asset());
    let entity = GraphViewUIBundle::new(asset.clone(), overlay_canvas()).spawn(&mut world);
    graph_view_ui_system(&mut world);
    ui_canvas_sync_system(&mut world);
    graph_view_ui_system(&mut world);
    let (node, old_handle) = {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        let view = state.element_handle("variables").unwrap();
        let records =
            acacia_ui_mount::presentation_collection(state, acacia_ui_api::UICollectionId::from_name("variables"))
                .unwrap();
        let handle = state.collection_item_handle(view, &records[0].key, "item").unwrap();
        (state.resolve(handle).unwrap(), handle)
    };
    assert!(asset.reload_with(fixture_asset_for_variable(10)));
    graph_view_ui_system(&mut world);
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        assert!(state.resolve(old_handle).is_err());
        let view = state.element_handle("variables").unwrap();
        let replacement =
            GraphViewElementId::Variable(acacia_graph_view::GraphViewVariableId::from_uuid(Uuid::from_u128(10)));
        let handle = state
            .collection_item_handle(view, &crate::projection::key(replacement), "item")
            .unwrap();
        assert_eq!(
            state.resolve(handle).unwrap(),
            node,
            "the row storage was recycled for the new graph record"
        );
    }
    assert!(world.resource_mut::<acacia_events::EngineEventQueue>().push_ui_action(
        entity,
        acacia_ui_mount::UIActionSource {
            node,
            element: old_handle,
            ..Default::default()
        },
        0,
        UIEventId::Click.at(UIEventPhase::End),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Pointer(pointer_facts()))
    ));
    graph_view_ui_system(&mut world);
    assert_eq!(
        world
            .get_component::<GraphViewer>(entity)
            .unwrap()
            .state()
            .selection()
            .count(),
        0
    );
}

#[test]
fn authored_scene_descriptor_restores_asset_and_surface_without_view_state() {
    let mut world = World::new();
    world.register_component::<GraphViewer>("GraphViewer");
    world.register_component::<GraphViewUI>("GraphViewUI");
    let mut registry = NodeComponentRegistry::new();
    register_graph_view_descriptor(&mut registry);
    let descriptor = registry.get_by_name("GraphViewer").unwrap();
    assert_eq!(descriptor.type_id, ComponentTypeId::of::<GraphViewer>());
    assert_eq!(descriptor.requires, vec!["UICanvas"]);

    let entity = world.spawn();
    let asset_id = AssetId::new();
    let value = acacia_binary::Value::Table(acacia_binary::Table::from_iter([
        ("Asset".to_owned(), acacia_binary::Value::String(asset_id.to_string())),
        ("Interactive".to_owned(), acacia_binary::Value::Boolean(false)),
    ]));
    (descriptor.deserialize_fn)(&mut world, entity, &value).unwrap();

    assert_eq!(
        world.get_component::<GraphViewer>(entity).unwrap().asset().id(),
        asset_id
    );
    assert!(!world.get_component::<GraphViewUI>(entity).unwrap().interactive());
    let serialized = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .unwrap();
    assert_eq!(serialized["Asset"].as_str(), Some(asset_id.to_string().as_str()));
    assert_eq!(serialized["Interactive"].as_bool(), Some(false));
}

fn graph_ui_world() -> World {
    let mut world = World::new();
    world.register_component::<GraphViewer>("GraphViewer");
    world.register_component::<GraphViewUI>("GraphViewUI");
    world.register_component::<UICanvas>("UICanvas");
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_events::EngineEventQueue::new());
    world
}

fn loaded_asset_handle(asset: acacia_graph_view::GraphView) -> Handle<acacia_graph_view::GraphView> {
    let handle = Handle::new(AssetId::new());
    assert!(handle.set_loading());
    assert!(handle.set_loaded(asset));
    handle
}

fn overlay_canvas() -> UICanvas {
    UICanvas {
        document_id: Handle::new(AssetId::NIL),
        mode: RenderMode::ScreenSpaceOverlay,
        scale_mode: CanvasScaleMode::ConstantPixelSize,
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_layer: 1,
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
        clock: None,
    }
}

fn fixture_asset() -> acacia_graph_view::GraphView {
    fixture_asset_for_variable(VARIABLE)
}

fn fixture_asset_for_variable(variable_id: u128) -> acacia_graph_view::GraphView {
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
                    direction: PortDirection::Output,
                    capacity: PortCapacity::Multi,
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
                    direction: PortDirection::Input,
                    capacity: PortCapacity::Multi,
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
            id: Uuid::from_u128(variable_id).into_bytes(),
            name: "Speed".to_owned(),
            data_type: RawGraphViewDescriptor {
                key: "type.float".to_owned(),
                label: "Float".to_owned(),
                color: None,
            },
            scope: VariableScope::Input,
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
    let bytes = acacia_binary::typed_payload::encode(GraphView::TYPE_NAME, &payload).unwrap();
    decode_graph_view_asset(&bytes).expect("fixture GraphView payload is valid")
}

/// A left-button click at the canvas origin, the only pointer facts these
/// projection tests need.
fn pointer_facts() -> UIPointerFacts {
    UIPointerFacts {
        pointer: UIPointerId::new(1),
        pointer_type: UIPointerType::Mouse,
        button: UIPointerButton::Primary,
        buttons: UIPointerButtons::EMPTY,
        window_x: 1.0,
        window_y: 1.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: UIUnitScalar::ZERO,
        click_count: 1,
    }
}

#[test]
fn graph_view_stylesheet_uses_borderless_subpanel_nodes_without_legacy_grays() {
    let asset = fixture_asset();
    let asset_handle = loaded_asset_handle(asset);
    let mut world = graph_ui_world();
    let bundle = GraphViewUIBundle::new(asset_handle, overlay_canvas());
    let entity = bundle.spawn(&mut world);

    graph_view_ui_system(&mut world);
    ui_canvas_sync_system(&mut world);
    graph_view_ui_system(&mut world);
    acacia_ui_mount::systems::ui_style_resolution_system(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).expect("generated document is mounted");
    let view = state.element_handle("elements").unwrap();
    let id = GraphViewElementId::Node(GraphViewNodeId::from_uuid(Uuid::from_u128(NODE_A)));
    let handle = state
        .collection_item_handle(view, &crate::projection::key(id), "node")
        .unwrap();
    let style = state.style(state.resolve(handle).unwrap());
    let actual = [
        style.background_color.r,
        style.background_color.g,
        style.background_color.b,
        style.background_color.a,
    ];
    let expected = [35.0 / 255.0, 37.0 / 255.0, 46.0 / 255.0, 1.0];
    assert!(
        actual
            .iter()
            .zip(expected)
            .all(|(channel, want)| (channel - want).abs() < 0.002),
        "expected SUBPANEL_BG #23252e, got {actual:?}"
    );
    assert_eq!(style.border_width.top.resolve(0.0), 0.0);

    let legacy: [[u8; 3]; 4] = [
        [0x05, 0x05, 0x05],
        [0x0a, 0x0a, 0x0a],
        [0x34, 0x34, 0x34],
        [0x50, 0x50, 0x50],
    ];
    for live in state.live_nodes() {
        let node = live.index();
        let node_style = live.style();
        let mut paints = Vec::new();
        if node_style.background_color.a > 0.0 {
            paints.push(("background", node_style.background_color));
        }
        if node_style.border_width.top.resolve(0.0) > 0.0 && node_style.border_color.top.a > 0.0 {
            paints.push(("border", node_style.border_color.top));
        }
        for (kind, color) in paints {
            for rgb in legacy {
                let expected = rgb.map(|c| f32::from(c) / 255.0);
                let matches = [color.r, color.g, color.b]
                    .iter()
                    .zip(expected)
                    .all(|(channel, want)| (channel - want).abs() < 0.002);
                assert!(!matches, "node {node} {kind} retained legacy color {rgb:02x?}");
            }
        }
    }
}
