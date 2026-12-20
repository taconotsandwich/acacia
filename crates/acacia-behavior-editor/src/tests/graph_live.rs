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
