//! Maps `acacia-animation3d` runtime inspection records onto Graph panel live
//! state overlays. Registered into [`GRAPH_LIVE_ADAPTERS`] behind `graph`.

use std::collections::BTreeMap;

use acacia_animation3d::graph::ANIMATION_GRAPH_DOMAIN_KEY;
use acacia_animation3d::graph::authoring::{
    AnimationGraphDescriptorKeys as Keys, AuthoredAnimationGraph, compile_authored_animation_graph,
};
use acacia_animation3d::inspection::{ANIMATION3D_INSPECTION_DOMAIN, ANIMATOR_INSPECTION_PAYLOAD, AnimatorInspection};
use acacia_binary::typed_payload;
use acacia_core::playback::{PlaybackResult, PlaybackRow};
use acacia_graph::{EdgeId, GraphDocument, NodeId};
use acacia_graph_editor::live::{
    GRAPH_LIVE_ADAPTERS, GraphEdgeLiveState, GraphLiveAdapter, GraphLiveContext, GraphLiveReading, GraphLiveStatus,
    GraphLiveTargetReading, GraphNodeLiveState, STALE_GRAPH_MESSAGE,
};
use acacia_inspection::InspectionSnapshot;

struct Animation3DGraphLiveAdapter;

impl GraphLiveAdapter for Animation3DGraphLiveAdapter {
    fn graph_domain(&self) -> &'static str {
        ANIMATION_GRAPH_DOMAIN_KEY
    }

    fn inspection_domain(&self) -> &'static str {
        ANIMATION3D_INSPECTION_DOMAIN
    }

    fn map_snapshot(
        &self,
        context: &GraphLiveContext<'_>,
        snapshot: &InspectionSnapshot,
    ) -> Result<GraphLiveReading, String> {
        let authored = compile_authored_animation_graph(context.document).ok();
        let authored_revision = authored.as_ref().and_then(|compiled| compiled.graph.revision().ok());
        let channel_state_edges = playback_channel_state_edges(context.document);

        let mut targets = Vec::new();
        for record in &snapshot.records {
            if record.identity.entity.is_nil() {
                continue;
            }
            let inspection: AnimatorInspection = typed_payload::decode(ANIMATOR_INSPECTION_PAYLOAD, &record.payload)
                .map_err(|error| format!("decode animation3d inspection record: {error}"))?;
            if inspection.graph != context.asset_id {
                continue;
            }
            let running_revision = inspection
                .graph_revision
                .or_else(|| record.identity.graph_revision.map(|revision| revision.revision));
            let stale = match (authored_revision, running_revision) {
                (Some(authored_rev), Some(running_rev)) => authored_rev != running_rev,
                _ => true,
            };

            let mut nodes = BTreeMap::new();
            let mut edges = BTreeMap::new();
            if !stale && let Some(compiled) = authored.as_ref() {
                populate_animator_overlay(compiled, &channel_state_edges, &inspection, &mut nodes, &mut edges);
            }

            targets.push(GraphLiveTargetReading {
                entity: record.identity.entity,
                running_revision,
                stale,
                nodes,
                edges,
                diagnostic: stale.then(|| STALE_GRAPH_MESSAGE.to_owned()),
            });
        }
        targets.sort_by_key(|target| target.entity);

        Ok(GraphLiveReading {
            authored_revision,
            targets,
        })
    }
}

#[linkme::distributed_slice(GRAPH_LIVE_ADAPTERS)]
static ANIMATION3D_GRAPH_LIVE_ADAPTER: &'static dyn GraphLiveAdapter = &Animation3DGraphLiveAdapter;

fn populate_animator_overlay(
    authored: &AuthoredAnimationGraph,
    channel_state_edges: &BTreeMap<NodeId, Vec<EdgeId>>,
    inspection: &AnimatorInspection,
    nodes: &mut BTreeMap<NodeId, GraphNodeLiveState>,
    edges: &mut BTreeMap<EdgeId, GraphEdgeLiveState>,
) {
    for active in &inspection.pose_graph.active_nodes {
        if let Some(node_id) = authored.source_node(active.source_node) {
            merge_node_state(
                nodes,
                node_id,
                GraphNodeLiveState {
                    status: GraphLiveStatus::Active,
                    progress: None,
                    value: None,
                    diagnostic: None,
                },
            );
        }
    }

    for playback in &inspection.playbacks {
        let Some(node_id) = playback.source_node.and_then(|source| authored.source_node(source)) else {
            continue;
        };
        let (status, diagnostic) = playback_status(playback.result);
        merge_node_state(
            nodes,
            node_id,
            GraphNodeLiveState {
                status,
                progress: sanitize_progress(playback.progress),
                value: format_playback_value(playback),
                diagnostic,
            },
        );
    }

    for channel in &inspection.pose_graph.channels {
        let Some(node_id) = channel.source_node.and_then(|source| authored.source_node(source)) else {
            continue;
        };
        let progress = sanitize_progress(channel.normalized_time);
        merge_node_state(
            nodes,
            node_id,
            GraphNodeLiveState {
                status: GraphLiveStatus::Active,
                progress,
                value: Some(channel.state_name.clone()),
                diagnostic: None,
            },
        );
        if let Some(edge_id) = channel_state_edges
            .get(&node_id)
            .and_then(|state_edges| state_edges.get(usize::from(channel.state)))
            .copied()
        {
            edges.insert(edge_id, GraphEdgeLiveState { active: true, progress });
        }
    }

    for transition in &inspection.blending.transitions {
        let source_node = transition.source_node.or_else(|| {
            inspection
                .pose_graph
                .channels
                .iter()
                .find(|channel| channel.channel == transition.channel)
                .and_then(|channel| channel.source_node)
        });
        let Some(node_id) = source_node.and_then(|source| authored.source_node(source)) else {
            continue;
        };
        let progress = sanitize_progress(Some(transition.progress));
        let percent = (progress.unwrap_or(0.0) * 100.0).round();
        let entry = nodes.entry(node_id).or_default();
        entry.status = GraphLiveStatus::Active;
        entry.progress = progress;
        entry.value = Some(format!("{} -> {} {percent:.0}%", transition.from, transition.to));
        if transition.interrupted {
            entry.diagnostic = Some("Transition interrupted".to_owned());
        }
        if let Some(edge_id) = channel_state_edges
            .get(&node_id)
            .and_then(|state_edges| state_edges.get(usize::from(transition.to_state)))
            .copied()
        {
            edges.insert(edge_id, GraphEdgeLiveState { active: true, progress });
        }
    }
}

fn playback_channel_state_edges(document: &GraphDocument) -> BTreeMap<NodeId, Vec<EdgeId>> {
    let mut result = BTreeMap::new();
    for node in &document.nodes {
        if node.kind.key.as_str() != Keys::NODE_PLAYBACK_CHANNEL {
            continue;
        }
        let mut incoming: Vec<(i32, usize, EdgeId)> = document
            .edges
            .iter()
            .enumerate()
            .filter_map(|(index, edge)| {
                if edge.to.node != node.id {
                    return None;
                }
                let target_port = edge.to.port?;
                let definition = node
                    .ports
                    .iter()
                    .find(|port| port.id == target_port)?
                    .definition
                    .key
                    .as_str();
                (definition == Keys::PORT_PLAYBACK_CHANNEL_STATES_POSE).then_some((
                    edge.order.unwrap_or(i32::MAX),
                    index,
                    edge.id,
                ))
            })
            .collect();
        incoming.sort_by_key(|(order, index, _)| (*order, *index));
        result.insert(node.id, incoming.into_iter().map(|(_, _, id)| id).collect());
    }
    result
}

fn playback_status(result: PlaybackResult) -> (GraphLiveStatus, Option<String>) {
    match result {
        PlaybackResult::Active => (GraphLiveStatus::Active, None),
        PlaybackResult::Completed => (GraphLiveStatus::Succeeded, None),
        PlaybackResult::Interrupted | PlaybackResult::Cancelled => (GraphLiveStatus::Failed, None),
        PlaybackResult::TargetLost => (GraphLiveStatus::Failed, Some("Playback target lost".to_owned())),
        PlaybackResult::Rejected => (GraphLiveStatus::Failed, Some("Playback rejected".to_owned())),
        PlaybackResult::Unknown => (GraphLiveStatus::Inactive, None),
    }
}

fn format_playback_value(row: &PlaybackRow) -> Option<String> {
    match (row.time.filter(|t| t.is_finite()), sanitize_progress(row.progress)) {
        (Some(time), Some(progress)) => Some(format!("{time:.2}s ({:.0}%)", progress * 100.0)),
        (Some(time), None) => Some(format!("{time:.2}s")),
        (None, Some(progress)) => Some(format!("{:.0}%", progress * 100.0)),
        (None, None) => None,
    }
}

fn sanitize_progress(progress: Option<f32>) -> Option<f32> {
    progress
        .filter(|value| value.is_finite())
        .map(|value| value.clamp(0.0, 1.0))
}

fn status_priority(status: GraphLiveStatus) -> u8 {
    match status {
        GraphLiveStatus::Inactive => 0,
        GraphLiveStatus::Succeeded => 1,
        GraphLiveStatus::Failed => 2,
        GraphLiveStatus::Active => 3,
    }
}

fn merge_node_state(nodes: &mut BTreeMap<NodeId, GraphNodeLiveState>, node_id: NodeId, incoming: GraphNodeLiveState) {
    let entry = nodes.entry(node_id).or_default();
    if status_priority(incoming.status) >= status_priority(entry.status) {
        entry.status = incoming.status;
    }
    if incoming.progress.is_some() {
        entry.progress = incoming.progress;
    }
    if incoming.value.is_some() {
        entry.value = incoming.value;
    }
    if incoming.diagnostic.is_some() {
        entry.diagnostic = incoming.diagnostic;
    }
}

#[cfg(test)]
mod tests {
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
        let revision = compiled.graph.revision().unwrap();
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
}
