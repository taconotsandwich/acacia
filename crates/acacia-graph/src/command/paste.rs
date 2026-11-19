//! Pasting a fragment: everything it holds under ids of its own, derived from the
//! transaction so that replaying the same command makes the same document.

use std::collections::HashMap;

use uuid::Uuid;

use super::{GraphCommandError, GraphCommandOutcome, require_nodes};
use crate::{
    EdgeId, GraphDocument, GraphElementId, GraphFragment, GraphValue, GroupId, NodeId, NoteId,
    PortId, TransactionId, VariableId,
};

/// Copy `fragment` into `graph` under fresh ids. A node whose parent stays behind
/// lands inside `parent`, or at the top level for `None`.
pub(super) fn paste_fragment(
    graph: &mut GraphDocument,
    fragment: &GraphFragment,
    offset: [f32; 2],
    parent: Option<NodeId>,
    transaction: TransactionId,
    ordinal: usize,
) -> Result<GraphCommandOutcome, GraphCommandError> {
    if fragment.domain.key != graph.domain.key {
        return Err(GraphCommandError::DomainMismatch {
            expected: graph.domain.key.to_string(),
            actual: fragment.domain.key.to_string(),
        });
    }
    require_nodes(graph, parent)?;

    let node_ids = fragment
        .nodes
        .iter()
        .map(|node| {
            (
                node.id,
                NodeId::from_uuid(paste_uuid(transaction, ordinal, "node", node.id.uuid())),
            )
        })
        .collect::<HashMap<_, _>>();
    let port_ids = fragment
        .nodes
        .iter()
        .flat_map(|node| &node.ports)
        .map(|port| {
            (
                port.id,
                PortId::from_uuid(paste_uuid(transaction, ordinal, "port", port.id.uuid())),
            )
        })
        .collect::<HashMap<_, _>>();
    let variable_ids = fragment
        .variables
        .iter()
        .map(|variable| {
            (
                variable.id,
                VariableId::from_uuid(paste_uuid(
                    transaction,
                    ordinal,
                    "variable",
                    variable.id.uuid(),
                )),
            )
        })
        .collect::<HashMap<_, _>>();

    let mut created = Vec::new();
    for source in &fragment.nodes {
        let mut node = source.clone();
        node.id = node_ids[&source.id];
        node.position[0] += offset[0];
        node.position[1] += offset[1];
        node.parent = source
            .parent
            .and_then(|parent| node_ids.get(&parent).copied())
            .or(parent);
        remap_properties(&mut node.properties, &node_ids, &variable_ids);
        created.push(GraphElementId::Node(node.id));
        for port in &mut node.ports {
            port.id = port_ids[&port.id];
            if let Some(value) = &mut port.default_value {
                remap_value(value, &node_ids, &variable_ids);
            }
            created.push(GraphElementId::Port(port.id));
        }
        graph.nodes.push(node);
    }
    for source in &fragment.edges {
        let (Some(from_node), Some(to_node)) = (
            node_ids.get(&source.from.node),
            node_ids.get(&source.to.node),
        ) else {
            continue;
        };
        let from_port = match source.from.port {
            Some(port) => match port_ids.get(&port) {
                Some(port) => Some(*port),
                None => continue,
            },
            None => None,
        };
        let to_port = match source.to.port {
            Some(port) => match port_ids.get(&port) {
                Some(port) => Some(*port),
                None => continue,
            },
            None => None,
        };
        let mut edge = source.clone();
        edge.id = EdgeId::from_uuid(paste_uuid(transaction, ordinal, "edge", source.id.uuid()));
        edge.from.node = *from_node;
        edge.from.port = from_port;
        edge.to.node = *to_node;
        edge.to.port = to_port;
        remap_properties(&mut edge.properties, &node_ids, &variable_ids);
        created.push(GraphElementId::Edge(edge.id));
        graph.edges.push(edge);
    }
    for source in &fragment.variables {
        let mut variable = source.clone();
        variable.id = variable_ids[&source.id];
        if let Some(value) = &mut variable.default_value {
            remap_value(value, &node_ids, &variable_ids);
        }
        created.push(GraphElementId::Variable(variable.id));
        graph.variables.push(variable);
    }
    for source in &fragment.groups {
        let mut group = source.clone();
        group.id = GroupId::from_uuid(paste_uuid(transaction, ordinal, "group", source.id.uuid()));
        group.bounds[0] += offset[0];
        group.bounds[1] += offset[1];
        group.members = source
            .members
            .iter()
            .filter_map(|member| node_ids.get(member).copied())
            .collect();
        created.push(GraphElementId::Group(group.id));
        graph.groups.push(group);
    }
    for source in &fragment.notes {
        let mut note = source.clone();
        note.id = NoteId::from_uuid(paste_uuid(transaction, ordinal, "note", source.id.uuid()));
        note.position[0] += offset[0];
        note.position[1] += offset[1];
        created.push(GraphElementId::Note(note.id));
        graph.notes.push(note);
    }
    created.sort_unstable();
    Ok(GraphCommandOutcome {
        affected: created.clone(),
        created,
    })
}

fn paste_uuid(transaction: TransactionId, ordinal: usize, kind: &str, original: Uuid) -> Uuid {
    let name = format!("{ordinal}:{kind}:{original}");
    Uuid::new_v5(&transaction.uuid(), name.as_bytes())
}

fn remap_properties(
    properties: &mut crate::PropertyMap,
    nodes: &HashMap<NodeId, NodeId>,
    variables: &HashMap<VariableId, VariableId>,
) {
    for value in properties.values_mut() {
        remap_value(value, nodes, variables);
    }
}

fn remap_value(
    value: &mut GraphValue,
    nodes: &HashMap<NodeId, NodeId>,
    variables: &HashMap<VariableId, VariableId>,
) {
    match value {
        GraphValue::Node(id) => {
            if let Some(replacement) = nodes.get(id) {
                *id = *replacement;
            }
        }
        GraphValue::Variable(id) => {
            if let Some(replacement) = variables.get(id) {
                *id = *replacement;
            }
        }
        GraphValue::List(list) => {
            for value in &mut list.values {
                remap_value(value, nodes, variables);
            }
        }
        GraphValue::Map(map) => {
            for value in map.values.values_mut() {
                remap_value(value, nodes, variables);
            }
        }
        _ => {}
    }
}
