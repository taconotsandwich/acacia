use acacia_api_desc::DescriptorRef;
use acacia_core::{PortCapacity, PortDirection};

use crate::{
    GraphChangeHints, GraphChangeSet, GraphDocument, GraphGroup, GraphId, GraphNode, GraphNote, GraphPort, GraphValue,
    GroupId, NodeId, NoteId, PortId, TransactionId, descriptor,
};

fn base_document() -> (GraphDocument, NodeId, PortId, GroupId, NoteId) {
    let domain = descriptor("acacia.test").unwrap();
    let mut doc = GraphDocument::new(GraphId::new(), domain, 1);
    let node_id = NodeId::new();
    let port_id = PortId::new();
    let group_id = GroupId::new();
    let note_id = NoteId::new();

    doc.nodes.push(GraphNode {
        id: node_id,
        kind: descriptor("acacia.test.node.source").unwrap(),
        kind_version: crate::BUILTIN_NODE_KIND_VERSION,
        position: [0.0, 0.0],
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports: vec![GraphPort {
            id: port_id,
            definition: descriptor("acacia.test.port.out").unwrap(),
            direction: PortDirection::Output,
            data_type: descriptor("acacia.graph.float").unwrap(),
            capacity: PortCapacity::Multi,
            default_value: None,
            order: 0,
            extensions: Default::default(),
        }],
        extensions: Default::default(),
    });
    doc.groups.push(GraphGroup {
        id: group_id,
        title: "Group".to_string(),
        bounds: [0.0, 0.0, 100.0, 100.0],
        members: vec![node_id],
        extensions: Default::default(),
    });
    doc.notes.push(GraphNote {
        id: note_id,
        title: Some("Note".to_string()),
        text: "body".to_string(),
        position: [10.0, 10.0],
        size: [80.0, 40.0],
        extensions: Default::default(),
    });
    (doc, node_id, port_id, group_id, note_id)
}

#[test]
fn element_hint_classifications_distinguish_ports_nodes_groups_and_notes() {
    let (before, node_id, port_id, group_id, note_id) = base_document();
    let hint_of = |after: &GraphDocument, target| {
        let changes = GraphChangeSet::between(TransactionId::new(), 0, 1, &before, after);
        changes
            .updated
            .iter()
            .find(|change| change.element == target)
            .map(|change| change.hints)
    };

    let mut port_default_changed = before.clone();
    port_default_changed.nodes[0].ports[0].default_value = Some(GraphValue::F64(1.0));
    assert_eq!(
        hint_of(&port_default_changed, crate::GraphElementId::Port(port_id)),
        Some(GraphChangeHints::VALUE)
    );

    let mut node_ext_changed = before.clone();
    node_ext_changed.nodes[0]
        .extensions
        .insert("meta".to_string(), toml::Value::Boolean(true));
    assert_eq!(
        hint_of(&node_ext_changed, crate::GraphElementId::Node(node_id)),
        Some(GraphChangeHints::SCHEMA)
    );

    let mut group_members_changed = before.clone();
    group_members_changed.groups[0].members.clear();
    assert_eq!(
        hint_of(&group_members_changed, crate::GraphElementId::Group(group_id)),
        Some(GraphChangeHints::TOPOLOGY | GraphChangeHints::PRESENTATION)
    );

    let mut note_ext_changed = before.clone();
    note_ext_changed.notes[0]
        .extensions
        .insert("tag".to_string(), toml::Value::Integer(7));
    assert_eq!(
        hint_of(&note_ext_changed, crate::GraphElementId::Note(note_id)),
        Some(GraphChangeHints::SCHEMA)
    );

    let _: DescriptorRef = before.domain;
}
