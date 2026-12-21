use acacia_core::AssetId;

use crate::{
    EdgeId, GraphActionError, GraphActionOutcome, GraphCommand, GraphContextAction, GraphContextTarget, GraphElementId,
    GraphId, NodeId, PortId,
};

#[test]
fn action_outcome_builders_populate_all_fields_and_round_trip() {
    let node_id = NodeId::new();
    let graph_id = GraphId::new();
    let asset_id = AssetId::new();
    let move_cmd = GraphCommand::ResizeNode {
        node: node_id,
        size: Some([120.0, 64.0]),
    };
    let delete_cmd = GraphCommand::DeleteElements {
        elements: vec![GraphElementId::Node(node_id)],
    };

    let outcome = GraphActionOutcome::new()
        .with_command(move_cmd.clone())
        .with_commands([delete_cmd.clone()])
        .with_open_asset(asset_id)
        .with_reveal_node(graph_id, node_id)
        .with_message("Opened subgraph");

    assert_eq!(outcome.commands, vec![move_cmd, delete_cmd]);
    assert_eq!(outcome.open_asset, Some(asset_id));
    assert_eq!(outcome.reveal_node, Some((graph_id, node_id)));
    assert_eq!(outcome.message.as_deref(), Some("Opened subgraph"));

    let encoded = serde_json::to_value(&outcome).unwrap();
    let decoded: GraphActionOutcome = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded, outcome);
}

#[test]
fn empty_action_outcome_omits_optional_fields() {
    let outcome = GraphActionOutcome::new();
    let encoded = serde_json::to_value(&outcome).unwrap();
    assert_eq!(encoded, serde_json::json!({}));
    let decoded: GraphActionOutcome = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded, outcome);
}

#[test]
fn context_target_and_action_round_trip() {
    let targets = [
        GraphContextTarget::Canvas { position: [12.5, -4.0] },
        GraphContextTarget::Node(NodeId::new()),
        GraphContextTarget::Edge(EdgeId::new()),
        GraphContextTarget::Port(PortId::new()),
        GraphContextTarget::Selection(vec![GraphElementId::Node(NodeId::new())]),
    ];
    for target in targets {
        let encoded = serde_json::to_value(&target).unwrap();
        let decoded: GraphContextTarget = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded, target);
    }

    let action = GraphContextAction {
        id: "shader.open_subgraph".to_string(),
        label: "Open Subgraph".to_string(),
        category: Some("Subgraph".to_string()),
        shortcut: Some("Ctrl+Enter".to_string()),
        enabled: true,
    };
    let encoded = serde_json::to_value(&action).unwrap();
    let decoded: GraphContextAction = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded, action);
}

#[test]
fn action_error_variants_format_clearly() {
    let unknown = GraphActionError::UnknownAction {
        id: "demo.missing".to_string(),
    };
    assert!(unknown.to_string().contains("demo.missing"));

    let invalid = GraphActionError::InvalidTarget {
        reason: "expected node".to_string(),
    };
    assert!(invalid.to_string().contains("expected node"));

    let unsupported = GraphActionError::Unsupported {
        reason: "read-only graph".to_string(),
    };
    assert!(unsupported.to_string().contains("read-only graph"));

    let domain = GraphActionError::Domain(Box::new(std::io::Error::other("domain boom")));
    assert!(domain.to_string().contains("domain boom"));
}
