use acacia_graph_view::{
    GraphViewDiagnosticSeverity, GraphViewEdgeId, GraphViewElementId, GraphViewExecutionStatus,
    GraphViewGraphId, GraphViewGroupId, GraphViewNodeId, GraphViewNoteId, GraphViewPortCapacity,
    GraphViewPortDirection, GraphViewPortId, GraphViewRuntimeDiagnostic, GraphViewSelectionMode,
    GraphViewState, GraphViewStateError, GraphViewTelemetry, GraphViewVariableId,
    GraphViewVariableScope, decode_graph_view_asset,
};
use acacia_graph_view_build::{
    GraphViewDescriptorSnapshot, GraphViewEdgeSnapshot, GraphViewEncodeError,
    GraphViewEndpointSnapshot, GraphViewGroupSnapshot, GraphViewNodeSnapshot,
    GraphViewNoteSnapshot, GraphViewPortSnapshot, GraphViewSnapshot, GraphViewVariableSnapshot,
    encode_graph_view_asset,
};
use uuid::Uuid;

fn uuid(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

fn descriptor(key: &str, label: &str) -> GraphViewDescriptorSnapshot {
    GraphViewDescriptorSnapshot {
        key: key.to_string(),
        label: label.to_string(),
        color: None,
    }
}

fn rich_snapshot() -> GraphViewSnapshot {
    let source = GraphViewNodeId::from_uuid(uuid(1));
    let sink = GraphViewNodeId::from_uuid(uuid(2));
    let output = GraphViewPortId::from_uuid(uuid(11));
    let input = GraphViewPortId::from_uuid(uuid(12));
    GraphViewSnapshot {
        graph_id: GraphViewGraphId::from_uuid(uuid(100)),
        domain: GraphViewDescriptorSnapshot {
            key: "acacia.shader.graph".to_string(),
            label: "Shader Graph".to_string(),
            color: Some([0.2, 0.4, 0.8, 1.0]),
        },
        domain_version: u32::MAX,
        title: "Runtime Preview".to_string(),
        nodes: vec![
            GraphViewNodeSnapshot {
                id: sink,
                descriptor: descriptor("acacia.shader.output", "Output"),
                category: "Output".to_string(),
                icon: Some("output".to_string()),
                summary: None,
                position: [240.0, 40.0],
                size: [120.0, 80.0],
                parent: None,
                ports: vec![GraphViewPortSnapshot {
                    id: input,
                    descriptor: descriptor("acacia.shader.output.color", "Color"),
                    data_type: descriptor("acacia.type.color", "Color"),
                    direction: GraphViewPortDirection::Input,
                    capacity: GraphViewPortCapacity::Single,
                    order: 0,
                    value_preview: Some("#ffffff".to_string()),
                }],
            },
            GraphViewNodeSnapshot {
                id: source,
                descriptor: descriptor("acacia.shader.color", "Color"),
                category: "Input".to_string(),
                icon: Some("palette".to_string()),
                summary: Some("Constant color".to_string()),
                position: [0.0, 0.0],
                size: [120.0, 80.0],
                parent: None,
                ports: vec![GraphViewPortSnapshot {
                    id: output,
                    descriptor: descriptor("acacia.shader.color.value", "Value"),
                    data_type: descriptor("acacia.type.color", "Color"),
                    direction: GraphViewPortDirection::Output,
                    capacity: GraphViewPortCapacity::Multi,
                    order: 0,
                    value_preview: Some("#ff8000".to_string()),
                }],
            },
        ],
        edges: vec![GraphViewEdgeSnapshot {
            id: GraphViewEdgeId::from_uuid(uuid(20)),
            descriptor: descriptor("acacia.graph.data", "Data"),
            from: GraphViewEndpointSnapshot {
                node: source,
                port: Some(output),
            },
            to: GraphViewEndpointSnapshot {
                node: sink,
                port: Some(input),
            },
            order: Some(0),
        }],
        variables: vec![GraphViewVariableSnapshot {
            id: GraphViewVariableId::from_uuid(uuid(30)),
            name: "Tint".to_string(),
            data_type: descriptor("acacia.type.color", "Color"),
            scope: GraphViewVariableScope::Input,
            order: 0,
            value_preview: Some("#ffffff".to_string()),
        }],
        groups: vec![GraphViewGroupSnapshot {
            id: GraphViewGroupId::from_uuid(uuid(40)),
            title: "Main".to_string(),
            bounds: [-10.0, -10.0, 380.0, 140.0],
            members: vec![sink, source],
        }],
        notes: vec![GraphViewNoteSnapshot {
            id: GraphViewNoteId::from_uuid(uuid(50)),
            title: Some("Telemetry".to_string()),
            text: "This note is safe presentation text.".to_string(),
            position: [20.0, 160.0],
            size: [200.0, 100.0],
        }],
    }
}

#[test]
fn deterministic_binary_round_trips_all_presentation_elements() {
    let snapshot = rich_snapshot();
    let bytes = encode_graph_view_asset(&snapshot).expect("encode");
    let asset = decode_graph_view_asset(&bytes).expect("decode");

    assert_eq!(asset.graph_id(), snapshot.graph_id);
    assert_eq!(asset.domain().key(), "acacia.shader.graph");
    assert_eq!(asset.domain().label(), "Shader Graph");
    assert_eq!(asset.domain_version(), u32::MAX);
    assert_eq!(asset.title(), "Runtime Preview");
    assert_eq!(asset.nodes().len(), 2);
    assert_eq!(asset.edges().len(), 1);
    assert_eq!(asset.variables().len(), 1);
    assert_eq!(asset.groups().len(), 1);
    assert_eq!(asset.notes().len(), 1);
    assert_eq!(asset.elements().count(), 8);
    assert_eq!(asset.bounds(), Some([-10.0, -10.0, 380.0, 270.0]));

    let source = GraphViewNodeId::from_uuid(uuid(1));
    assert_eq!(asset.node(source).unwrap().descriptor().label(), "Color");
    assert_eq!(asset.node(source).unwrap().ports()[0].order(), 0);
}

#[test]
fn encoder_is_canonical_across_input_vector_order() {
    let original = rich_snapshot();
    let mut reordered = original.clone();
    reordered.nodes.reverse();
    for node in &mut reordered.nodes {
        node.ports.reverse();
    }
    reordered.edges.reverse();
    reordered.variables.reverse();
    reordered.groups.reverse();
    reordered.notes.reverse();
    for group in &mut reordered.groups {
        group.members.reverse();
    }

    assert_eq!(
        encode_graph_view_asset(&original).unwrap(),
        encode_graph_view_asset(&reordered).unwrap()
    );
}

#[test]
fn encoder_rejects_invalid_topology_before_cache_publication() {
    let mut snapshot = rich_snapshot();
    snapshot.edges[0].to.node = GraphViewNodeId::from_uuid(uuid(999));
    let error = encode_graph_view_asset(&snapshot).unwrap_err();
    assert!(matches!(error, GraphViewEncodeError::InvalidSnapshot(_)));
}

#[test]
fn transient_state_can_only_target_baked_elements() {
    let bytes = encode_graph_view_asset(&rich_snapshot()).unwrap();
    let asset = decode_graph_view_asset(&bytes).unwrap();
    let node = GraphViewElementId::Node(GraphViewNodeId::from_uuid(uuid(1)));
    let port = GraphViewElementId::Port(GraphViewPortId::from_uuid(uuid(11)));
    let edge = GraphViewElementId::Edge(GraphViewEdgeId::from_uuid(uuid(20)));
    let mut state = GraphViewState::default();

    state.set_pan([10.0, -8.0]).unwrap();
    state.set_zoom(1.5).unwrap();
    state
        .select(&asset, node, GraphViewSelectionMode::Replace)
        .unwrap();
    state.set_hovered(&asset, Some(edge)).unwrap();
    let diagnostic =
        GraphViewRuntimeDiagnostic::new(GraphViewDiagnosticSeverity::Warning, "value is clamped")
            .unwrap();
    let telemetry = GraphViewTelemetry::new(GraphViewExecutionStatus::Running)
        .with_progress(0.5)
        .unwrap()
        .with_activity(1.0)
        .unwrap()
        .with_value_preview("#ff8000")
        .unwrap()
        .with_diagnostic(diagnostic);
    state.set_telemetry(&asset, port, telemetry).unwrap();

    assert_eq!(state.pan(), [10.0, -8.0]);
    assert_eq!(state.zoom(), 1.5);
    assert_eq!(state.selection().collect::<Vec<_>>(), vec![node]);
    assert_eq!(state.hovered(), Some(edge));
    assert_eq!(state.telemetry(port).unwrap().progress(), Some(0.5));

    let unknown = GraphViewElementId::Node(GraphViewNodeId::from_uuid(uuid(999)));
    assert_eq!(
        state.select(&asset, unknown, GraphViewSelectionMode::Add),
        Err(GraphViewStateError::UnknownElement(unknown))
    );
}
