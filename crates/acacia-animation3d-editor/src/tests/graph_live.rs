use super::*;
use acacia_animation3d::inspection::{
    ActiveNode, AnimatorBlending, AnimatorPoseGraph, ChannelInspection, TransitionInspection,
};
use acacia_core::AssetId;
use acacia_core::playback::{PlaybackContribution, PlaybackHandle, PlaybackOwner, PlaybackPhase};
use acacia_graph::{
    GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphNode, GraphPort, GraphValue, PortId, descriptor,
};
use acacia_inspection::{GraphRevision, InspectionIdentity, InspectionRecord, PlaySessionId};
use uuid::Uuid;

fn channel_graph() -> (GraphDocument, NodeId, NodeId, NodeId, EdgeId, EdgeId) {
    let mut document = GraphDocument::new(GraphId::new(), descriptor(ANIMATION_GRAPH_DOMAIN_KEY).unwrap(), 0);
    let idle = GraphNode {
        id: NodeId::new(),
        kind: descriptor(Keys::NODE_REST_POSE).unwrap(),
        kind_version: 0,
        parent: None,
        order: None,
        position: [0.0, 0.0],
        authored_size: None,
        ports: vec![GraphPort {
            id: PortId::new(),
            definition: descriptor(Keys::PORT_REST_POSE_POSE).unwrap(),
            direction: acacia_core::PortDirection::Output,
            data_type: descriptor(Keys::TYPE_POSE).unwrap(),
            capacity: acacia_core::PortCapacity::Multi,
            order: 0,
            default_value: None,
            extensions: BTreeMap::new(),
        }],
        properties: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let jump = GraphNode {
        id: NodeId::new(),
        kind: descriptor(Keys::NODE_REST_POSE).unwrap(),
        kind_version: 0,
        parent: None,
        order: None,
        position: [0.0, 140.0],
        authored_size: None,
        ports: vec![GraphPort {
            id: PortId::new(),
            definition: descriptor(Keys::PORT_REST_POSE_POSE).unwrap(),
            direction: acacia_core::PortDirection::Output,
            data_type: descriptor(Keys::TYPE_POSE).unwrap(),
            capacity: acacia_core::PortCapacity::Multi,
            order: 0,
            default_value: None,
            extensions: BTreeMap::new(),
        }],
        properties: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let channel = GraphNode {
        id: NodeId::new(),
        kind: descriptor(Keys::NODE_PLAYBACK_CHANNEL).unwrap(),
        kind_version: 0,
        parent: None,
        order: None,
        position: [260.0, 60.0],
        authored_size: None,
        ports: vec![
            GraphPort {
                id: PortId::new(),
                definition: descriptor(Keys::PORT_PLAYBACK_CHANNEL_STATES_POSE).unwrap(),
                direction: acacia_core::PortDirection::Input,
                data_type: descriptor(Keys::TYPE_POSE).unwrap(),
                capacity: acacia_core::PortCapacity::Multi,
                order: 0,
                default_value: None,
                extensions: BTreeMap::new(),
            },
            GraphPort {
                id: PortId::new(),
                definition: descriptor(Keys::PORT_PLAYBACK_CHANNEL_POSE).unwrap(),
                direction: acacia_core::PortDirection::Output,
                data_type: descriptor(Keys::TYPE_POSE).unwrap(),
                capacity: acacia_core::PortCapacity::Multi,
                order: 1,
                default_value: None,
                extensions: BTreeMap::new(),
            },
        ],
        properties: BTreeMap::from([(
            descriptor(Keys::PROPERTY_STATES).unwrap().key,
            GraphValue::List(acacia_graph::GraphListValue {
                element_type: descriptor(Keys::TYPE_STATE).unwrap(),
                values: vec![
                    GraphValue::Map(acacia_graph::GraphMapValue {
                        value_type: descriptor(Keys::TYPE_STATE).unwrap(),
                        values: BTreeMap::from([("name".to_owned(), GraphValue::String("Idle".to_owned()))]),
                    }),
                    GraphValue::Map(acacia_graph::GraphMapValue {
                        value_type: descriptor(Keys::TYPE_STATE).unwrap(),
                        values: BTreeMap::from([("name".to_owned(), GraphValue::String("Jump".to_owned()))]),
                    }),
                ],
            }),
        )]),
        extensions: BTreeMap::new(),
    };
    let output = GraphNode {
        id: NodeId::new(),
        kind: descriptor(Keys::NODE_OUTPUT).unwrap(),
        kind_version: 0,
        parent: None,
        order: None,
        position: [520.0, 60.0],
        authored_size: None,
        ports: vec![GraphPort {
            id: PortId::new(),
            definition: descriptor(Keys::PORT_OUTPUT_INPUT).unwrap(),
            direction: acacia_core::PortDirection::Input,
            data_type: descriptor(Keys::TYPE_POSE).unwrap(),
            capacity: acacia_core::PortCapacity::Single,
            order: 0,
            default_value: None,
            extensions: BTreeMap::new(),
        }],
        properties: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let edge_idle = GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_POSE).unwrap(),
        from: GraphEndpoint {
            node: idle.id,
            port: Some(idle.ports[0].id),
        },
        to: GraphEndpoint {
            node: channel.id,
            port: Some(channel.ports[0].id),
        },
        order: Some(0),
        properties: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let edge_jump = GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_POSE).unwrap(),
        from: GraphEndpoint {
            node: jump.id,
            port: Some(jump.ports[0].id),
        },
        to: GraphEndpoint {
            node: channel.id,
            port: Some(channel.ports[0].id),
        },
        order: Some(1),
        properties: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let edge_out = GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_POSE).unwrap(),
        from: GraphEndpoint {
            node: channel.id,
            port: Some(channel.ports[1].id),
        },
        to: GraphEndpoint {
            node: output.id,
            port: Some(output.ports[0].id),
        },
        order: None,
        properties: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let (idle_id, jump_id, channel_id) = (idle.id, jump.id, channel.id);
    let (edge_idle_id, edge_jump_id) = (edge_idle.id, edge_jump.id);
    document.nodes = vec![idle, jump, channel, output];
    document.edges = vec![edge_idle, edge_jump, edge_out];
    (document, idle_id, jump_id, channel_id, edge_idle_id, edge_jump_id)
}

fn source_id_of(compiled: &AuthoredAnimationGraph, node: NodeId) -> u32 {
    (0..64)
        .find(|id| compiled.source_node(*id) == Some(node))
        .expect("node compiles to a runtime source id")
}

#[test]
fn maps_active_nodes_playbacks_transitions_and_stale_revisions() {
    let (document, idle_id, jump_id, channel_id, _edge_idle_id, edge_jump_id) = channel_graph();
    let compiled = compile_authored_animation_graph(&document).expect("valid animation graph");
    let revision = acacia_animation3d::engine::graph_revision(&compiled.graph).unwrap();
    let idle_src = source_id_of(&compiled, idle_id);
    let jump_src = source_id_of(&compiled, jump_id);
    let channel_src = source_id_of(&compiled, channel_id);
    let asset_id = AssetId::new();
    let walker = Uuid::from_u128(10);
    let stale_walker = Uuid::from_u128(20);

    let fresh = AnimatorInspection {
        graph: asset_id,
        graph_revision: Some(revision),
        playbacks: vec![PlaybackRow {
            handle: PlaybackHandle::INVALID,
            owner: PlaybackOwner::NONE,
            asset: None,
            source_node: Some(jump_src),
            time: Some(0.3),
            progress: Some(0.6),
            phase: PlaybackPhase::Playing,
            result: PlaybackResult::Active,
            contribution: PlaybackContribution::Active,
        }],
        blending: AnimatorBlending {
            transitions: vec![TransitionInspection {
                channel: 0,
                source_node: Some(channel_src),
                from_state: 0,
                from: "Idle".to_owned(),
                to_state: 1,
                to: "Jump".to_owned(),
                progress: 0.4,
                from_frozen_pose: false,
                interrupted: false,
            }],
            ..AnimatorBlending::default()
        },
        pose_graph: AnimatorPoseGraph {
            active_nodes: vec![ActiveNode {
                source_node: idle_src,
                kind: "RestPose".to_owned(),
            }],
            channels: vec![ChannelInspection {
                channel: 0,
                source_node: Some(channel_src),
                state: 0,
                state_name: "Idle".to_owned(),
                states: vec!["Idle".to_owned(), "Jump".to_owned()],
                normalized_time: Some(0.25),
            }],
            ..AnimatorPoseGraph::default()
        },
    };
    let stale = AnimatorInspection {
        graph: asset_id,
        graph_revision: Some(revision.wrapping_add(1)),
        ..AnimatorInspection {
            graph: asset_id,
            graph_revision: None,
            playbacks: Vec::new(),
            blending: AnimatorBlending::default(),
            pose_graph: AnimatorPoseGraph::default(),
        }
    };

    let snapshot = InspectionSnapshot {
        session: PlaySessionId::fresh(),
        domain: ANIMATION3D_INSPECTION_DOMAIN.to_owned(),
        frame: 14,
        records: vec![
            InspectionRecord {
                identity: InspectionIdentity {
                    entity: stale_walker,
                    graph_revision: Some(GraphRevision {
                        graph: asset_id.value(),
                        revision: revision.wrapping_add(1),
                    }),
                    execution: None,
                    source_node: None,
                },
                payload: typed_payload::encode(ANIMATOR_INSPECTION_PAYLOAD, &stale).unwrap(),
            },
            InspectionRecord {
                identity: InspectionIdentity {
                    entity: walker,
                    graph_revision: Some(GraphRevision {
                        graph: asset_id.value(),
                        revision,
                    }),
                    execution: None,
                    source_node: None,
                },
                payload: typed_payload::encode(ANIMATOR_INSPECTION_PAYLOAD, &fresh).unwrap(),
            },
        ],
    };

    let reading = Animation3DGraphLiveAdapter
        .map_snapshot(
            &GraphLiveContext {
                asset_id,
                document: &document,
            },
            &snapshot,
        )
        .expect("adapter maps animation snapshot");

    assert_eq!(reading.authored_revision, Some(revision));
    assert_eq!(reading.targets.len(), 2);
    assert_eq!(reading.targets[0].entity, walker);
    assert!(!reading.targets[0].stale);
    assert_eq!(
        reading.targets[0].nodes.get(&idle_id).unwrap().status,
        GraphLiveStatus::Active
    );
    assert_eq!(reading.targets[0].nodes.get(&jump_id).unwrap().progress, Some(0.6));
    assert_eq!(
        reading.targets[0].nodes.get(&channel_id).unwrap().value.as_deref(),
        Some("Idle -> Jump 40%")
    );
    assert_eq!(
        reading.targets[0].edges.get(&edge_jump_id),
        Some(&GraphEdgeLiveState {
            active: true,
            progress: Some(0.4),
        })
    );

    assert_eq!(reading.targets[1].entity, stale_walker);
    assert!(reading.targets[1].stale);
    assert_eq!(reading.targets[1].diagnostic.as_deref(), Some(STALE_GRAPH_MESSAGE));
    assert!(reading.targets[1].nodes.is_empty());
}
