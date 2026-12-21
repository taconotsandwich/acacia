use std::collections::BTreeMap;

use uuid::Uuid;

use crate::{
    EdgeId, GraphEdgeLiveState, GraphLiveReading, GraphLiveRecord, GraphLiveRevision, GraphLiveSnapshot,
    GraphLiveStatus, GraphLiveTargetReading, GraphNodeLiveState, NodeId,
};

#[test]
fn status_names_match_wire_spelling() {
    assert_eq!(GraphLiveStatus::Inactive.as_str(), "inactive");
    assert_eq!(GraphLiveStatus::Active.as_str(), "active");
    assert_eq!(GraphLiveStatus::Succeeded.as_str(), "succeeded");
    assert_eq!(GraphLiveStatus::Failed.as_str(), "failed");
}

#[test]
fn live_snapshot_and_reading_round_trip_json() {
    let entity = Uuid::new_v4();
    let graph = Uuid::new_v4();
    let node = NodeId::new();
    let edge = EdgeId::new();

    let snapshot = GraphLiveSnapshot {
        session: Uuid::new_v4(),
        domain: "test.live.runtime".to_string(),
        frame: 42,
        records: vec![GraphLiveRecord {
            entity,
            graph_revision: Some(GraphLiveRevision { graph, revision: 7 }),
            execution: Some(3),
            source_node: Some(node.value()),
            payload: vec![1, 2, 3, 4],
        }],
    };
    let encoded_snap = serde_json::to_value(&snapshot).unwrap();
    let decoded_snap: GraphLiveSnapshot = serde_json::from_value(encoded_snap).unwrap();
    assert_eq!(decoded_snap, snapshot);

    let mut nodes = BTreeMap::new();
    nodes.insert(
        node,
        GraphNodeLiveState {
            status: GraphLiveStatus::Active,
            progress: Some(0.5),
            value: Some("running".to_string()),
            diagnostic: None,
        },
    );
    let mut edges = BTreeMap::new();
    edges.insert(
        edge,
        GraphEdgeLiveState {
            active: true,
            progress: Some(0.25),
        },
    );
    let reading = GraphLiveReading {
        authored_revision: Some(7),
        targets: vec![GraphLiveTargetReading {
            entity,
            running_revision: Some(7),
            stale: false,
            nodes,
            edges,
            diagnostic: None,
        }],
    };
    let encoded_reading = serde_json::to_value(&reading).unwrap();
    let decoded_reading: GraphLiveReading = serde_json::from_value(encoded_reading).unwrap();
    assert_eq!(decoded_reading, reading);
}
