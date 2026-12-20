//! Maps `acacia-behavior` runtime inspection records onto Graph panel live
//! state overlays. Registered into [`GRAPH_LIVE_ADAPTERS`] behind `graph`.

use std::collections::{BTreeMap, BTreeSet};

use acacia_behavior::authoring::{BEHAVIOR_GRAPH_DOMAIN_KEY, BehaviorGraphDescriptorKeys as Keys, authored_revision};
use acacia_behavior::inspection::{BEHAVIOR_INSPECTION_DOMAIN, BEHAVIOR_RECORD_PAYLOAD, BehaviorRecord};
use acacia_binary::typed_payload;
use acacia_graph::{EdgeId, GraphDocument, GraphValue, NodeId};
use acacia_graph_editor::live::{
    GRAPH_LIVE_ADAPTERS, GraphEdgeLiveState, GraphLiveAdapter, GraphLiveContext, GraphLiveReading, GraphLiveStatus,
    GraphLiveTargetReading, GraphNodeLiveState, STALE_GRAPH_MESSAGE,
};
use acacia_inspection::InspectionSnapshot;
use uuid::Uuid;

struct BehaviorGraphLiveAdapter;

impl GraphLiveAdapter for BehaviorGraphLiveAdapter {
    fn graph_domain(&self) -> &'static str {
        BEHAVIOR_GRAPH_DOMAIN_KEY
    }

    fn inspection_domain(&self) -> &'static str {
        BEHAVIOR_INSPECTION_DOMAIN
    }

    fn map_snapshot(
        &self,
        context: &GraphLiveContext<'_>,
        snapshot: &InspectionSnapshot,
    ) -> Result<GraphLiveReading, String> {
        let authored_rev = authored_revision(context.document);
        let graph_uuid = context.document.id.value();
        let document_nodes: BTreeSet<NodeId> = context.document.nodes.iter().map(|node| node.id).collect();
        let condition_nodes = condition_nodes_by_leaf(context.document);
        let transition_edges = transition_edges_by_target(context.document);

        let mut entities: BTreeMap<Uuid, EntityAccumulator> = BTreeMap::new();
        for record in &snapshot.records {
            let Some(graph_rev) = record.identity.graph_revision else {
                continue;
            };
            if graph_rev.graph != graph_uuid {
                continue;
            }
            let payload: BehaviorRecord = typed_payload::decode(BEHAVIOR_RECORD_PAYLOAD, &record.payload)
                .map_err(|error| format!("decode behavior inspection record: {error}"))?;
            let acc = entities.entry(record.identity.entity).or_default();
            acc.running_revision = Some(graph_rev.revision);

            let source_node = record
                .identity
                .source_node
                .map(NodeId::from_uuid)
                .filter(|node| document_nodes.contains(node));

            match payload {
                BehaviorRecord::Brain { paused, conditions, .. } => {
                    if paused {
                        acc.paused = true;
                    }
                    for condition in conditions {
                        if let Some(forced) = condition.forced {
                            acc.forced_conditions.insert(condition.name, forced);
                        }
                    }
                }
                BehaviorRecord::State { state, .. } => {
                    if let Some(node_id) = source_node {
                        acc.active_states.insert(node_id);
                        merge_node_state(
                            &mut acc.nodes,
                            node_id,
                            GraphNodeLiveState {
                                status: GraphLiveStatus::Active,
                                progress: None,
                                value: Some(state),
                                diagnostic: None,
                            },
                        );
                    }
                }
                BehaviorRecord::Task { leaf, .. } => {
                    if let Some(node_id) = source_node {
                        merge_node_state(
                            &mut acc.nodes,
                            node_id,
                            GraphNodeLiveState {
                                status: GraphLiveStatus::Active,
                                progress: None,
                                value: Some(leaf),
                                diagnostic: None,
                            },
                        );
                    }
                }
                BehaviorRecord::Node { status, .. } => {
                    if let Some(node_id) = source_node {
                        let mapped = parse_layer_status(&status);
                        merge_node_state(
                            &mut acc.nodes,
                            node_id,
                            GraphNodeLiveState {
                                status: mapped,
                                progress: None,
                                value: Some(status),
                                diagnostic: None,
                            },
                        );
                    }
                }
                BehaviorRecord::History {
                    event,
                    detail,
                    status,
                    cause,
                    ..
                } => {
                    if (event == "transition" || event == "forced_transition")
                        && let Some(to_node) = source_node
                    {
                        acc.last_transitions.insert(to_node, parse_transition_from(&detail));
                    } else if event == "task_exited"
                        && status.as_deref() == Some("Failure")
                        && let (Some(node_id), Some(cause)) = (source_node, cause)
                    {
                        acc.failure_causes.insert(node_id, cause);
                    }
                }
            }
        }

        let mut targets = Vec::with_capacity(entities.len());
        for (entity, mut acc) in entities {
            for (leaf, forced) in &acc.forced_conditions {
                if let Some(nodes) = condition_nodes.get(leaf) {
                    for &node_id in nodes {
                        let entry = acc.nodes.entry(node_id).or_default();
                        entry.value = Some(format!("forced {forced}"));
                    }
                }
            }
            for (node_id, cause) in acc.failure_causes {
                if let Some(entry) = acc.nodes.get_mut(&node_id)
                    && entry.status == GraphLiveStatus::Failed
                    && entry.diagnostic.is_none()
                {
                    entry.diagnostic = Some(cause);
                }
            }
            let mut edges = BTreeMap::new();
            for (to_node, from_name) in &acc.last_transitions {
                if !acc.active_states.contains(to_node) {
                    continue;
                }
                if let Some(edge_id) = find_transition_edge(&transition_edges, *to_node, from_name.as_deref()) {
                    edges.insert(
                        edge_id,
                        GraphEdgeLiveState {
                            active: true,
                            progress: None,
                        },
                    );
                }
            }

            let stale = match (authored_rev, acc.running_revision) {
                (Some(authored), Some(running)) => authored != running,
                _ => true,
            };
            let diagnostic = if stale {
                Some(STALE_GRAPH_MESSAGE.to_owned())
            } else if acc.paused {
                Some("Behavior brain is paused.".to_owned())
            } else {
                None
            };
            targets.push(GraphLiveTargetReading {
                entity,
                running_revision: acc.running_revision,
                stale,
                nodes: acc.nodes,
                edges,
                diagnostic,
            });
        }

        Ok(GraphLiveReading {
            authored_revision: authored_rev,
            targets,
        })
    }
}

#[linkme::distributed_slice(GRAPH_LIVE_ADAPTERS)]
static BEHAVIOR_GRAPH_LIVE_ADAPTER: &'static dyn GraphLiveAdapter = &BehaviorGraphLiveAdapter;

#[derive(Default)]
struct EntityAccumulator {
    running_revision: Option<u64>,
    paused: bool,
    nodes: BTreeMap<NodeId, GraphNodeLiveState>,
    active_states: BTreeSet<NodeId>,
    forced_conditions: BTreeMap<String, bool>,
    last_transitions: BTreeMap<NodeId, Option<String>>,
    failure_causes: BTreeMap<NodeId, String>,
}

fn parse_layer_status(status: &str) -> GraphLiveStatus {
    match status {
        "Running" => GraphLiveStatus::Active,
        "Success" => GraphLiveStatus::Succeeded,
        "Failure" => GraphLiveStatus::Failed,
        _ => GraphLiveStatus::Inactive,
    }
}

fn parse_transition_from(detail: &str) -> Option<String> {
    let (_, rest) = detail.split_once(": ")?;
    let (from, _) = rest.split_once(" -> ")?;
    (from != "(none)").then(|| from.to_owned())
}

fn condition_nodes_by_leaf(document: &GraphDocument) -> BTreeMap<String, Vec<NodeId>> {
    let mut map: BTreeMap<String, Vec<NodeId>> = BTreeMap::new();
    for node in &document.nodes {
        if node.kind.key.as_str() != Keys::NODE_CONDITION {
            continue;
        }
        let Some(GraphValue::String(leaf)) = node
            .properties
            .iter()
            .find(|(key, _)| key.as_str() == Keys::PROPERTY_LEAF)
            .map(|(_, value)| value)
        else {
            continue;
        };
        map.entry(leaf.clone()).or_default().push(node.id);
    }
    map
}

fn transition_edges_by_target(document: &GraphDocument) -> BTreeMap<NodeId, Vec<(Option<String>, EdgeId)>> {
    let mut state_names: BTreeMap<NodeId, String> = BTreeMap::new();
    for node in &document.nodes {
        if node.kind.key.as_str() != Keys::NODE_STATE {
            continue;
        }
        if let Some(GraphValue::String(name)) = node
            .properties
            .iter()
            .find(|(key, _)| key.as_str() == Keys::PROPERTY_NAME)
            .map(|(_, value)| value)
        {
            state_names.insert(node.id, name.clone());
        }
    }

    let mut edges: BTreeMap<NodeId, Vec<(Option<String>, EdgeId)>> = BTreeMap::new();
    for edge in &document.edges {
        if edge.kind.key.as_str() != Keys::EDGE_TRANSITION {
            continue;
        }
        let from_name = state_names.get(&edge.from.node).cloned();
        edges.entry(edge.to.node).or_default().push((from_name, edge.id));
    }
    edges
}

fn find_transition_edge(
    edges: &BTreeMap<NodeId, Vec<(Option<String>, EdgeId)>>,
    to_node: NodeId,
    from_name: Option<&str>,
) -> Option<EdgeId> {
    let candidates = edges.get(&to_node)?;
    if let Some(from) = from_name
        && let Some((_, edge_id)) = candidates
            .iter()
            .find(|(candidate_from, _)| candidate_from.as_deref() == Some(from))
    {
        return Some(*edge_id);
    }
    candidates
        .iter()
        .find(|(candidate_from, _)| candidate_from.is_none())
        .map(|(_, edge_id)| *edge_id)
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
    if (entry.value.is_none() || incoming.status == GraphLiveStatus::Active)
        && let Some(value) = incoming.value
    {
        entry.value = Some(value);
    }
    if incoming.diagnostic.is_some() {
        entry.diagnostic = incoming.diagnostic;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_behavior::authoring::{
        BEHAVIOR_GRAPH_DOMAIN_VERSION, BehaviorGraphSchema, BehaviorTaskCatalog, behavior_graph_domain,
    };
    use acacia_behavior::inspection::ConditionRecord;
    use acacia_core::AssetId;
    use acacia_graph::{DescriptorKey, GraphEdge, GraphEndpoint, GraphId, GraphSchemaProvider, descriptor};
    use acacia_inspection::{GraphRevision, InspectionIdentity, InspectionRecord, PlaySessionId};

    fn key(raw: &str) -> DescriptorKey {
        descriptor(raw).expect("valid behavior key").key
    }

    fn behavior_document() -> (GraphDocument, NodeId, NodeId, NodeId, NodeId, EdgeId) {
        let schema = BehaviorGraphSchema::new(BehaviorTaskCatalog::absent()).schema();
        let mut document = GraphDocument::new(GraphId::new(), behavior_graph_domain(), BEHAVIOR_GRAPH_DOMAIN_VERSION);
        let add = |doc: &mut GraphDocument, kind: &str, parent: Option<NodeId>| -> NodeId {
            let parent_node = parent.map(|id| doc.node(id).unwrap());
            let node = schema
                .node_kind(&key(kind))
                .unwrap()
                .instantiate([0.0, 0.0], parent_node)
                .unwrap();
            let id = node.id;
            doc.nodes.push(node);
            id
        };
        let set = |doc: &mut GraphDocument, node: NodeId, prop: &str, value: GraphValue| {
            doc.nodes
                .iter_mut()
                .find(|candidate| candidate.id == node)
                .unwrap()
                .properties
                .insert(key(prop), value);
        };

        let root = add(&mut document, Keys::NODE_ROOT, None);
        let fsm = add(&mut document, Keys::NODE_FSM, Some(root));
        set(
            &mut document,
            fsm,
            Keys::PROPERTY_NAME,
            GraphValue::String("Main".to_owned()),
        );

        let idle = add(&mut document, Keys::NODE_STATE, Some(fsm));
        set(
            &mut document,
            idle,
            Keys::PROPERTY_NAME,
            GraphValue::String("Idle".to_owned()),
        );
        set(&mut document, idle, Keys::PROPERTY_INITIAL, GraphValue::Bool(true));

        let combat = add(&mut document, Keys::NODE_STATE, Some(fsm));
        set(
            &mut document,
            combat,
            Keys::PROPERTY_NAME,
            GraphValue::String("Combat".to_owned()),
        );

        let tree = add(&mut document, Keys::NODE_BT, Some(combat));
        set(
            &mut document,
            tree,
            Keys::PROPERTY_NAME,
            GraphValue::String("CombatTree".to_owned()),
        );
        let seq = add(&mut document, Keys::NODE_SEQUENCE, Some(tree));
        let cond = add(&mut document, Keys::NODE_CONDITION, Some(seq));
        set(
            &mut document,
            cond,
            Keys::PROPERTY_LEAF,
            GraphValue::String("Ready".to_owned()),
        );
        document.nodes.iter_mut().find(|n| n.id == cond).unwrap().order = Some(0);
        let task = add(&mut document, Keys::NODE_TASK, Some(seq));
        set(
            &mut document,
            task,
            Keys::PROPERTY_LEAF,
            GraphValue::String("Strike".to_owned()),
        );
        document.nodes.iter_mut().find(|n| n.id == task).unwrap().order = Some(1);

        let from_port = document
            .node(idle)
            .unwrap()
            .ports
            .iter()
            .find(|p| p.definition.key.as_str() == Keys::PORT_STATE_OUT)
            .unwrap()
            .id;
        let to_port = document
            .node(combat)
            .unwrap()
            .ports
            .iter()
            .find(|p| p.definition.key.as_str() == Keys::PORT_STATE_IN)
            .unwrap()
            .id;
        let transition_edge = GraphEdge {
            id: EdgeId::new(),
            kind: descriptor(Keys::EDGE_TRANSITION).unwrap(),
            from: GraphEndpoint {
                node: idle,
                port: Some(from_port),
            },
            to: GraphEndpoint {
                node: combat,
                port: Some(to_port),
            },
            order: None,
            properties: BTreeMap::from([(key(Keys::PROPERTY_CONDITION), GraphValue::String("Ready".to_owned()))]),
            extensions: BTreeMap::new(),
        };
        let edge_id = transition_edge.id;
        document.edges.push(transition_edge);
        (document, idle, combat, cond, task, edge_id)
    }

    fn record(
        entity: Uuid,
        graph: Uuid,
        revision: u64,
        source_node: Option<NodeId>,
        payload: &BehaviorRecord,
    ) -> InspectionRecord {
        InspectionRecord {
            identity: InspectionIdentity {
                entity,
                graph_revision: Some(GraphRevision { graph, revision }),
                execution: None,
                source_node: source_node.map(NodeId::value),
            },
            payload: typed_payload::encode(BEHAVIOR_RECORD_PAYLOAD, payload).unwrap(),
        }
    }

    #[test]
    fn maps_behavior_states_tasks_nodes_forced_conditions_transitions_and_stale() {
        let (document, _idle, combat, cond, task, edge_id) = behavior_document();
        let revision = authored_revision(&document).expect("document compiles");
        let graph_id = document.id.value();
        let entity = Uuid::from_u128(1);
        let stale_entity = Uuid::from_u128(2);

        let snapshot = InspectionSnapshot {
            session: PlaySessionId::fresh(),
            domain: BEHAVIOR_INSPECTION_DOMAIN.to_owned(),
            frame: 8,
            records: vec![
                record(
                    entity,
                    graph_id,
                    revision,
                    None,
                    &BehaviorRecord::Brain {
                        instance: 1,
                        status: "Running".to_owned(),
                        phase: "Active".to_owned(),
                        paused: false,
                        conditions: vec![ConditionRecord {
                            leaf: 0,
                            name: "Ready".to_owned(),
                            forced: Some(true),
                        }],
                    },
                ),
                record(
                    entity,
                    graph_id,
                    revision,
                    Some(combat),
                    &BehaviorRecord::State {
                        instance: 1,
                        region: "Main".to_owned(),
                        state: "Combat".to_owned(),
                    },
                ),
                record(
                    entity,
                    graph_id,
                    revision,
                    Some(cond),
                    &BehaviorRecord::Node {
                        instance: 1,
                        region: "CombatTree".to_owned(),
                        path: "0/0".to_owned(),
                        node_kind: "Condition".to_owned(),
                        status: "Success".to_owned(),
                    },
                ),
                record(
                    entity,
                    graph_id,
                    revision,
                    Some(task),
                    &BehaviorRecord::Task {
                        instance: 1,
                        region: "CombatTree".to_owned(),
                        path: "0/1".to_owned(),
                        leaf: "Strike".to_owned(),
                    },
                ),
                record(
                    entity,
                    graph_id,
                    revision,
                    Some(combat),
                    &BehaviorRecord::History {
                        instance: 1,
                        sequence: 3,
                        event: "transition".to_owned(),
                        detail: "Main: Idle -> Combat".to_owned(),
                        status: None,
                        cause: None,
                    },
                ),
                record(
                    stale_entity,
                    graph_id,
                    revision.wrapping_add(1),
                    None,
                    &BehaviorRecord::Brain {
                        instance: 2,
                        status: "Running".to_owned(),
                        phase: "Active".to_owned(),
                        paused: false,
                        conditions: Vec::new(),
                    },
                ),
            ],
        };

        let reading = BehaviorGraphLiveAdapter
            .map_snapshot(
                &GraphLiveContext {
                    asset_id: AssetId::new(),
                    document: &document,
                },
                &snapshot,
            )
            .expect("adapter maps behavior snapshot");

        assert_eq!(reading.authored_revision, Some(revision));
        assert_eq!(reading.targets.len(), 2);

        let live = &reading.targets[0];
        assert_eq!(live.entity, entity);
        assert!(!live.stale);
        assert_eq!(live.nodes.get(&combat).unwrap().status, GraphLiveStatus::Active);
        assert_eq!(live.nodes.get(&combat).unwrap().value.as_deref(), Some("Combat"));
        assert_eq!(live.nodes.get(&cond).unwrap().status, GraphLiveStatus::Succeeded);
        assert_eq!(live.nodes.get(&cond).unwrap().value.as_deref(), Some("forced true"));
        assert_eq!(live.nodes.get(&task).unwrap().status, GraphLiveStatus::Active);
        assert_eq!(live.nodes.get(&task).unwrap().value.as_deref(), Some("Strike"));
        assert_eq!(
            live.edges.get(&edge_id),
            Some(&GraphEdgeLiveState {
                active: true,
                progress: None,
            })
        );

        let stale = &reading.targets[1];
        assert_eq!(stale.entity, stale_entity);
        assert!(stale.stale);
        assert_eq!(stale.diagnostic.as_deref(), Some(STALE_GRAPH_MESSAGE));
    }
}
