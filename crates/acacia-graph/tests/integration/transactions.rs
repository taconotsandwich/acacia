use std::collections::{BTreeMap, HashSet};

use acacia_core::{PortCapacity, PortDirection, VariableScope};
use acacia_graph::{
    CoalesceKey, EdgeId, GraphChangeHints, GraphCommand, GraphElementId, GraphFragment, GraphGroup, GraphNode,
    GraphNote, GraphPort, GraphSourceDocument, GraphTransaction, GraphTransactionError, GraphValue, GraphVariable,
    GroupId, NodeId, NoteId, PortId, VariableId, descriptor,
};

const RICH: &[u8] = include_bytes!("../fixtures/rich.acaciadata");

fn graph() -> acacia_graph::GraphDocument {
    GraphSourceDocument::parse(RICH).unwrap().into_graph()
}

mod hierarchy;
mod paste;

#[test]
fn a_document_setting_is_set_and_removed_by_a_command() {
    let graph = graph();
    let setting = descriptor("acacia.test.setting").unwrap().key;
    assert!(!graph.settings.contains_key(&setting));
    let set = |graph: &acacia_graph::GraphDocument, value| {
        let mut transaction = GraphTransaction::begin(graph, 7, "setting", CoalesceKey::none()).unwrap();
        transaction
            .apply(GraphCommand::SetGraphSetting {
                setting: setting.clone(),
                value,
            })
            .unwrap();
        transaction.commit().unwrap().after().clone()
    };

    let held = set(&graph, Some(GraphValue::F64(2.0)));
    assert_eq!(held.settings[&setting], GraphValue::F64(2.0));
    assert_eq!(set(&held, None).settings, graph.settings);
}

#[test]
fn invalid_command_batch_is_atomic() {
    let graph = graph();
    let node = graph.nodes[0].id;
    let mut duplicate = graph.edges[0].clone();
    duplicate.id = EdgeId::new();
    let mut transaction = GraphTransaction::begin(&graph, 7, "invalid batch", CoalesceKey::none()).unwrap();

    let result = transaction.apply_all([
        GraphCommand::MoveNodes {
            positions: BTreeMap::from([(node, [99.0, 101.0])]),
        },
        GraphCommand::Connect { edge: duplicate },
    ]);
    assert!(matches!(result, Err(GraphTransactionError::InvalidCandidate(_))));
    assert_eq!(transaction.preview_document(), &graph);
    assert!(transaction.commands().is_empty());
}

#[test]
fn replace_single_removes_old_edge_and_adds_new_edge_atomically() {
    let graph = graph();
    let old_edge = graph.edges[0].id;
    let mut replacement = graph.edges[0].clone();
    replacement.id = EdgeId::new();
    let new_edge = replacement.id;
    let mut transaction = GraphTransaction::begin(&graph, 1, "replace", CoalesceKey::none()).unwrap();
    transaction
        .apply(GraphCommand::ReplaceConnection { edge: replacement })
        .unwrap();
    let commit = transaction.commit().unwrap();

    assert_eq!(commit.after().edges.len(), 1);
    assert_eq!(commit.after().edges[0].id, new_edge);
    assert!(commit.changes().removed.contains(&GraphElementId::Edge(old_edge)));
    assert!(commit.changes().added.contains(&GraphElementId::Edge(new_edge)));
    assert!(commit.changes().hints.contains(GraphChangeHints::TOPOLOGY));
}

#[test]
fn deleting_node_cascades_ports_edges_parent_and_group_membership() {
    let mut graph = graph();
    graph.nodes[1].parent = Some(graph.nodes[0].id);
    let deleted = graph.nodes[0].id;
    let deleted_ports = graph.nodes[0].ports.iter().map(|port| port.id).collect::<Vec<_>>();
    let edge = graph.edges[0].id;
    let mut transaction = GraphTransaction::begin(&graph, 10, "delete source", CoalesceKey::none()).unwrap();
    transaction
        .apply(GraphCommand::DeleteElements {
            elements: vec![GraphElementId::Node(deleted)],
        })
        .unwrap();
    let commit = transaction.commit().unwrap();

    assert!(commit.after().node(deleted).is_none());
    assert!(deleted_ports.iter().all(|port| commit.after().port(*port).is_none()));
    assert!(commit.after().edges.iter().all(|item| item.id != edge));
    assert_eq!(commit.after().nodes[0].parent, None);
    assert!(!commit.after().groups[0].members.contains(&deleted));
    assert_eq!(commit.undo_document(), graph);
    assert_eq!(commit.redo_document(), *commit.after());
}

#[test]
fn preview_is_read_only_and_cancel_restores_original_revision() {
    let graph = graph();
    let node = graph.nodes[0].id;
    let mut transaction =
        GraphTransaction::begin(&graph, 42, "drag", CoalesceKey::named(format!("move:{node}")).unwrap()).unwrap();
    transaction
        .apply(GraphCommand::MoveNodes {
            positions: BTreeMap::from([(node, [500.0, 600.0])]),
        })
        .unwrap();

    let preview = transaction.preview();
    assert_eq!(preview.document().node(node).unwrap().position, [500.0, 600.0]);
    assert_eq!(preview.changes().revision_before, 42);
    assert_eq!(preview.changes().revision_after, 42);
    assert!(preview.changes().hints.contains(GraphChangeHints::GEOMETRY));
    assert_eq!(graph.node(node).unwrap().position, [10.0, 20.0]);

    let cancelled = transaction.cancel();
    assert_eq!(cancelled.revision, 42);
    assert_eq!(cancelled.document(), &graph);
}

#[test]
fn commit_advances_revision_and_classifies_geometry_and_value_changes() {
    let graph = graph();
    let node = graph.nodes[0].id;
    let mut transaction = GraphTransaction::begin(&graph, 3, "move/value", CoalesceKey::none()).unwrap();
    transaction
        .apply_all([
            GraphCommand::MoveNodes {
                positions: BTreeMap::from([(node, [30.0, 40.0])]),
            },
            GraphCommand::SetNodeProperty {
                node,
                property: "acacia.test.factor".parse().unwrap(),
                value: Some(GraphValue::F64(0.9)),
            },
        ])
        .unwrap();
    let commit = transaction.commit().unwrap();

    assert_eq!(commit.revision_before, 3);
    assert_eq!(commit.revision_after, 4);
    assert!(
        commit
            .changes()
            .hints
            .contains(GraphChangeHints::GEOMETRY | GraphChangeHints::VALUE)
    );
    assert!(commit.changes().hints.contains(GraphChangeHints::DIAGNOSTICS));
    assert!(!commit.changes().is_empty());
}

#[test]
fn variable_group_note_and_port_vocabulary_is_transactional() {
    let graph = graph();
    let node = graph.nodes[0].id;
    let variable = GraphVariable {
        id: VariableId::new(),
        name: "Draft".to_string(),
        data_type: descriptor("acacia.graph.float").unwrap(),
        scope: VariableScope::Local,
        default_value: None,
        order: 4,
        extensions: Default::default(),
    };
    let group = GraphGroup {
        id: GroupId::new(),
        title: "Created".to_string(),
        bounds: [20.0, 30.0, 100.0, 80.0],
        members: Vec::new(),
        extensions: Default::default(),
    };
    let note = GraphNote {
        id: NoteId::new(),
        title: None,
        text: "draft".to_string(),
        position: [1.0, 2.0],
        size: [80.0, 60.0],
        extensions: Default::default(),
    };
    let port = GraphPort {
        id: PortId::new(),
        definition: descriptor("acacia.test.port.extra").unwrap(),
        direction: PortDirection::Output,
        data_type: descriptor("acacia.graph.float").unwrap(),
        capacity: PortCapacity::None,
        default_value: None,
        order: 10,
        extensions: Default::default(),
    };

    let mut transaction = GraphTransaction::begin(&graph, 0, "mixed authoring", CoalesceKey::none()).unwrap();
    transaction
        .apply_all([
            GraphCommand::CreateVariable {
                variable: variable.clone(),
            },
            GraphCommand::RenameVariable {
                variable: variable.id,
                name: "Amount".to_string(),
            },
            GraphCommand::SetVariableDefault {
                variable: variable.id,
                value: Some(GraphValue::F64(0.75)),
            },
            GraphCommand::CreateGroup { group: group.clone() },
            GraphCommand::MoveIntoGroup {
                group: group.id,
                nodes: vec![node],
            },
            GraphCommand::SetGroupBounds {
                group: group.id,
                bounds: [40.0, 50.0, 200.0, 140.0],
            },
            GraphCommand::CreateNote { note: note.clone() },
            GraphCommand::EditNote {
                note: note.id,
                title: Some("Intent".to_string()),
                text: "finished".to_string(),
            },
            GraphCommand::MoveNote {
                note: note.id,
                position: [9.0, 11.0],
            },
            GraphCommand::ResizeNote {
                note: note.id,
                size: [120.0, 90.0],
            },
            GraphCommand::CreatePort {
                node,
                port: port.clone(),
            },
            GraphCommand::ReorderPort {
                node,
                port: port.id,
                order: 2,
            },
            GraphCommand::SetPortDefault {
                node,
                port: port.id,
                value: Some(GraphValue::F64(2.0)),
            },
        ])
        .unwrap();
    let commit = transaction.commit().unwrap();

    let variable_after = commit
        .after()
        .variables
        .iter()
        .find(|item| item.id == variable.id)
        .unwrap();
    assert_eq!(variable_after.name, "Amount");
    assert_eq!(variable_after.default_value, Some(GraphValue::F64(0.75)));
    let group_after = commit.after().groups.iter().find(|item| item.id == group.id).unwrap();
    assert_eq!(group_after.members, vec![node]);
    assert_eq!(group_after.bounds, [40.0, 50.0, 200.0, 140.0]);
    let note_after = commit.after().notes.iter().find(|item| item.id == note.id).unwrap();
    assert_eq!(note_after.title.as_deref(), Some("Intent"));
    assert_eq!(note_after.position, [9.0, 11.0]);
    assert_eq!(note_after.size, [120.0, 90.0]);
    let (_, port_after) = commit.after().port(port.id).unwrap();
    assert_eq!(port_after.order, 2);
    assert_eq!(port_after.default_value, Some(GraphValue::F64(2.0)));
    assert!(commit.changes().hints.contains(GraphChangeHints::TOPOLOGY));
    assert!(commit.changes().hints.contains(GraphChangeHints::GEOMETRY));
    assert!(commit.changes().hints.contains(GraphChangeHints::VALUE));
    assert!(commit.changes().hints.contains(GraphChangeHints::PRESENTATION));
}

#[test]
fn coalesce_key_requires_same_nonempty_key_and_contiguous_revisions() {
    let graph = graph();
    let node = graph.nodes[0].id;
    let key = CoalesceKey::named(format!("move:{node}")).unwrap();
    let mut first = GraphTransaction::begin(&graph, 0, "move 1", key.clone()).unwrap();
    first
        .apply(GraphCommand::MoveNodes {
            positions: BTreeMap::from([(node, [11.0, 21.0])]),
        })
        .unwrap();
    let first = first.commit().unwrap();
    let mut second = GraphTransaction::begin(first.after(), 1, "move 2", key).unwrap();
    second
        .apply(GraphCommand::MoveNodes {
            positions: BTreeMap::from([(node, [12.0, 22.0])]),
        })
        .unwrap();
    let second = second.commit().unwrap();
    assert!(first.can_coalesce_with(&second));

    let mut third = GraphTransaction::begin(second.after(), 2, "move 3", CoalesceKey::none()).unwrap();
    third
        .apply(GraphCommand::MoveNodes {
            positions: BTreeMap::from([(node, [13.0, 23.0])]),
        })
        .unwrap();
    assert!(!second.can_coalesce_with(&third.commit().unwrap()));
}

#[test]
fn no_op_transaction_does_not_advance_revision() {
    let graph = graph();
    let transaction = GraphTransaction::begin(&graph, 9, "noop", CoalesceKey::none()).unwrap();
    assert!(matches!(transaction.commit(), Err(GraphTransactionError::NoChanges)));
}

#[test]
fn remaining_initial_commands_compose_and_undo_exactly() {
    let graph = graph();
    let extra_node = GraphNode {
        id: NodeId::new(),
        kind: descriptor("acacia.test.node.extra").unwrap(),
        kind_version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
        position: [700.0, 80.0],
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    };
    let extra_variable = GraphVariable {
        id: VariableId::new(),
        name: "Temporary".to_string(),
        data_type: descriptor("acacia.graph.float").unwrap(),
        scope: VariableScope::Local,
        default_value: None,
        order: 9,
        extensions: Default::default(),
    };
    let extra_group = GraphGroup {
        id: GroupId::new(),
        title: "Temporary".to_string(),
        bounds: [680.0, 60.0, 200.0, 160.0],
        members: Vec::new(),
        extensions: Default::default(),
    };
    let extra_note = GraphNote {
        id: NoteId::new(),
        title: None,
        text: "Temporary".to_string(),
        position: [700.0, 260.0],
        size: [100.0, 80.0],
        extensions: Default::default(),
    };
    let edge = graph.edges[0].id;
    let mut create = GraphTransaction::begin(&graph, 0, "create extras", CoalesceKey::none()).unwrap();
    create
        .apply_all([
            GraphCommand::CreateNode {
                node: extra_node.clone(),
            },
            GraphCommand::ResizeNode {
                node: extra_node.id,
                size: Some([190.0, 120.0]),
            },
            GraphCommand::SetEdgeProperty {
                edge,
                property: "acacia.test.weight".parse().unwrap(),
                value: Some(GraphValue::F64(0.4)),
            },
            GraphCommand::CreateVariable {
                variable: extra_variable.clone(),
            },
            GraphCommand::CreateGroup {
                group: extra_group.clone(),
            },
            GraphCommand::CreateNote {
                note: extra_note.clone(),
            },
        ])
        .unwrap();
    let created = create.commit().unwrap();
    assert_eq!(
        created.after().node(extra_node.id).unwrap().authored_size,
        Some([190.0, 120.0])
    );
    assert_eq!(
        created.after().edges[0]
            .properties
            .get(&"acacia.test.weight".parse().unwrap()),
        Some(&GraphValue::F64(0.4))
    );

    let preview_port = graph.nodes[0]
        .ports
        .iter()
        .find(|port| port.capacity == PortCapacity::None)
        .unwrap()
        .id;
    let original_group = graph.groups[0].id;
    let grouped_node = graph.nodes[1].id;
    let mut remove = GraphTransaction::begin(
        created.after(),
        created.revision_after,
        "remove extras",
        CoalesceKey::none(),
    )
    .unwrap();
    remove
        .apply_all([
            GraphCommand::RemoveFromGroup {
                group: original_group,
                nodes: vec![grouped_node],
            },
            GraphCommand::RemovePort {
                node: graph.nodes[0].id,
                port: preview_port,
            },
            GraphCommand::Disconnect { edge },
            GraphCommand::DeleteVariable {
                variable: extra_variable.id,
            },
            GraphCommand::DeleteElements {
                elements: vec![
                    GraphElementId::Node(extra_node.id),
                    GraphElementId::Group(extra_group.id),
                    GraphElementId::Note(extra_note.id),
                ],
            },
        ])
        .unwrap();
    let removed = remove.commit().unwrap();
    assert!(removed.after().node(extra_node.id).is_none());
    assert!(removed.after().port(preview_port).is_none());
    assert!(removed.after().edges.is_empty());
    assert!(
        !removed
            .after()
            .variables
            .iter()
            .any(|variable| variable.id == extra_variable.id)
    );
    assert!(!removed.after().groups[0].members.contains(&grouped_node));
    assert_eq!(removed.undo_document(), *created.after());
}

#[test]
fn removing_connected_port_cascades_its_edge() {
    let graph = graph();
    let node = graph.nodes[1].id;
    let port = graph.nodes[1].ports[0].id;
    let edge = graph.edges[0].id;
    let mut transaction = GraphTransaction::begin(&graph, 0, "remove input", CoalesceKey::none()).unwrap();
    transaction.apply(GraphCommand::RemovePort { node, port }).unwrap();
    let commit = transaction.commit().unwrap();
    assert!(commit.after().port(port).is_none());
    assert!(commit.after().edges.iter().all(|candidate| candidate.id != edge));
    assert!(commit.changes().removed.contains(&GraphElementId::Port(port)));
    assert!(commit.changes().removed.contains(&GraphElementId::Edge(edge)));
}

#[test]
fn deleting_single_port_keeps_sibling_ports_on_node() {
    let graph = graph();
    let node = graph.nodes[0].id;
    let removed = graph.nodes[0].ports[0].id;
    let kept = graph.nodes[0].ports[1].id;
    let mut transaction = GraphTransaction::begin(&graph, 0, "delete port", CoalesceKey::none()).unwrap();
    transaction
        .apply(GraphCommand::DeleteElements {
            elements: vec![GraphElementId::Port(removed)],
        })
        .unwrap();
    let commit = transaction.commit().unwrap();
    assert!(commit.after().port(removed).is_none());
    assert!(commit.after().port(kept).is_some());
    assert_eq!(commit.after().node(node).unwrap().ports.len(), 1);
}

#[test]
fn change_hints_distinguish_port_edge_variable_and_note_updates() {
    let graph = graph();
    let node = graph.nodes[0].id;
    let original_port = graph.nodes[0].ports[1].clone();
    let mut replaced_port = original_port.clone();
    replaced_port.capacity = PortCapacity::Single;

    let original_edge = graph.edges[0].clone();
    let mut replaced_edge = original_edge.clone();
    replaced_edge.order = Some(9);

    let variable_id = graph.variables[0].id;
    let note = graph.notes[0].clone();

    let mut transaction = GraphTransaction::begin(&graph, 0, "update elements", CoalesceKey::none()).unwrap();
    transaction
        .apply_all([
            GraphCommand::RemovePort {
                node,
                port: original_port.id,
            },
            GraphCommand::CreatePort {
                node,
                port: replaced_port,
            },
            GraphCommand::Disconnect { edge: original_edge.id },
            GraphCommand::Connect { edge: replaced_edge },
            GraphCommand::SetVariableDefault {
                variable: variable_id,
                value: Some(GraphValue::F64(42.0)),
            },
            GraphCommand::EditNote {
                note: note.id,
                title: Some("Updated Title".to_string()),
                text: note.text.clone(),
            },
        ])
        .unwrap();
    let commit = transaction.commit().unwrap();
    let hint_of = |target: GraphElementId| {
        commit
            .changes()
            .updated
            .iter()
            .find(|change| change.element == target)
            .map(|change| change.hints)
    };
    assert_eq!(
        hint_of(GraphElementId::Port(original_port.id)),
        Some(GraphChangeHints::TOPOLOGY | GraphChangeHints::SCHEMA)
    );
    assert_eq!(
        hint_of(GraphElementId::Edge(original_edge.id)),
        Some(GraphChangeHints::TOPOLOGY)
    );
    assert_eq!(
        hint_of(GraphElementId::Variable(variable_id)),
        Some(GraphChangeHints::VALUE)
    );
    assert_eq!(
        hint_of(GraphElementId::Note(note.id)),
        Some(GraphChangeHints::VALUE | GraphChangeHints::PRESENTATION)
    );
}

#[test]
fn transaction_exposes_revision_before_outcome_affected_and_missing_group_checks() {
    let graph = graph();
    let node = graph.nodes[0].id;
    let mut transaction = GraphTransaction::begin(&graph, 5, "resize", CoalesceKey::none()).unwrap();
    assert_eq!(transaction.revision_before(), 5);

    let outcome = transaction
        .apply(GraphCommand::ResizeNode {
            node,
            size: Some([100.0, 80.0]),
        })
        .unwrap();
    assert_eq!(outcome.affected, vec![GraphElementId::Node(node)]);
    assert_eq!(transaction.commands().len(), 1);

    let missing_group = GroupId::new();
    let err = transaction
        .apply(GraphCommand::DeleteElements {
            elements: vec![GraphElementId::Group(missing_group)],
        })
        .unwrap_err();
    assert!(matches!(
        err,
        GraphTransactionError::Command {
            source: acacia_graph::GraphCommandError::MissingElement(id),
            ..
        } if id == GraphElementId::Group(missing_group)
    ));

    let commit = transaction.commit().unwrap();
    assert_eq!(commit.commands().len(), 1);
}
