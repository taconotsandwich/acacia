use std::collections::{BTreeMap, HashMap, HashSet};

use acacia_api_desc::DescriptorKey;
use uuid::Uuid;

use crate::{
    EdgeId, GraphDocument, GraphEdge, GraphElementId, GraphFragment, GraphGroup, GraphNode,
    GraphNote, GraphPort, GraphValue, GraphVariable, GroupId, NodeId, NoteId, PortCapacity, PortId,
    TransactionId, VariableId,
};

#[derive(Debug, Clone, PartialEq)]
pub enum GraphCommand {
    CreateNode {
        node: GraphNode,
    },
    DeleteElements {
        elements: Vec<GraphElementId>,
    },
    MoveNodes {
        positions: BTreeMap<NodeId, [f32; 2]>,
    },
    ResizeNode {
        node: NodeId,
        size: Option<[f32; 2]>,
    },
    SetNodeProperty {
        node: NodeId,
        property: DescriptorKey,
        value: Option<GraphValue>,
    },
    CreatePort {
        node: NodeId,
        port: GraphPort,
    },
    RemovePort {
        node: NodeId,
        port: PortId,
    },
    ReorderPort {
        node: NodeId,
        port: PortId,
        order: i32,
    },
    SetPortDefault {
        node: NodeId,
        port: PortId,
        value: Option<GraphValue>,
    },
    Connect {
        edge: GraphEdge,
    },
    ReplaceConnection {
        edge: GraphEdge,
    },
    Disconnect {
        edge: EdgeId,
    },
    SetEdgeProperty {
        edge: EdgeId,
        property: DescriptorKey,
        value: Option<GraphValue>,
    },
    CreateVariable {
        variable: GraphVariable,
    },
    RenameVariable {
        variable: VariableId,
        name: String,
    },
    SetVariableDefault {
        variable: VariableId,
        value: Option<GraphValue>,
    },
    DeleteVariable {
        variable: VariableId,
    },
    CreateGroup {
        group: GraphGroup,
    },
    MoveIntoGroup {
        group: GroupId,
        nodes: Vec<NodeId>,
    },
    RemoveFromGroup {
        group: GroupId,
        nodes: Vec<NodeId>,
    },
    SetGroupBounds {
        group: GroupId,
        bounds: [f32; 4],
    },
    CreateNote {
        note: GraphNote,
    },
    EditNote {
        note: NoteId,
        title: Option<String>,
        text: String,
    },
    MoveNote {
        note: NoteId,
        position: [f32; 2],
    },
    ResizeNote {
        note: NoteId,
        size: [f32; 2],
    },
    PasteFragment {
        fragment: GraphFragment,
        offset: [f32; 2],
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GraphCommandOutcome {
    pub created: Vec<GraphElementId>,
    pub affected: Vec<GraphElementId>,
}

#[derive(Debug, thiserror::Error)]
pub enum GraphCommandError {
    #[error("graph element {0:?} does not exist")]
    MissingElement(GraphElementId),
    #[error("node {node} does not own port {port}")]
    PortOwnership { node: NodeId, port: PortId },
    #[error("cannot paste domain '{actual}' into graph domain '{expected}'")]
    DomainMismatch { expected: String, actual: String },
}

pub(crate) fn apply_command(
    graph: &mut GraphDocument,
    command: &GraphCommand,
    transaction: TransactionId,
    ordinal: usize,
) -> Result<GraphCommandOutcome, GraphCommandError> {
    match command {
        GraphCommand::CreateNode { node } => {
            let mut created = vec![GraphElementId::Node(node.id)];
            created.extend(node.ports.iter().map(|port| GraphElementId::Port(port.id)));
            graph.nodes.push(node.clone());
            Ok(GraphCommandOutcome {
                affected: created.clone(),
                created,
            })
        }
        GraphCommand::DeleteElements { elements } => delete_elements(graph, elements),
        GraphCommand::MoveNodes { positions } => {
            require_nodes(graph, positions.keys().copied())?;
            for node in &mut graph.nodes {
                if let Some(position) = positions.get(&node.id) {
                    node.position = *position;
                }
            }
            Ok(affected(
                positions.keys().copied().map(GraphElementId::Node),
            ))
        }
        GraphCommand::ResizeNode { node, size } => {
            require_node_mut(graph, *node)?.authored_size = *size;
            Ok(affected([GraphElementId::Node(*node)]))
        }
        GraphCommand::SetNodeProperty {
            node,
            property,
            value,
        } => {
            set_property(
                &mut require_node_mut(graph, *node)?.properties,
                property,
                value,
            );
            Ok(affected([GraphElementId::Node(*node)]))
        }
        GraphCommand::CreatePort { node, port } => {
            require_node_mut(graph, *node)?.ports.push(port.clone());
            Ok(GraphCommandOutcome {
                created: vec![GraphElementId::Port(port.id)],
                affected: vec![GraphElementId::Node(*node), GraphElementId::Port(port.id)],
            })
        }
        GraphCommand::RemovePort { node, port } => {
            let owner = require_node_mut(graph, *node)?;
            let before = owner.ports.len();
            owner.ports.retain(|candidate| candidate.id != *port);
            if owner.ports.len() == before {
                return Err(GraphCommandError::PortOwnership {
                    node: *node,
                    port: *port,
                });
            }
            let removed_edges = incident_edge_ids(graph, *port);
            graph.edges.retain(|edge| !removed_edges.contains(&edge.id));
            let mut outcome = affected([GraphElementId::Node(*node), GraphElementId::Port(*port)]);
            outcome
                .affected
                .extend(removed_edges.into_iter().map(GraphElementId::Edge));
            Ok(outcome)
        }
        GraphCommand::ReorderPort { node, port, order } => {
            require_port_mut(graph, *node, *port)?.order = *order;
            Ok(affected([GraphElementId::Port(*port)]))
        }
        GraphCommand::SetPortDefault { node, port, value } => {
            require_port_mut(graph, *node, *port)?.default_value = value.clone();
            Ok(affected([GraphElementId::Port(*port)]))
        }
        GraphCommand::Connect { edge } => {
            graph.edges.push(edge.clone());
            Ok(GraphCommandOutcome {
                created: vec![GraphElementId::Edge(edge.id)],
                affected: vec![GraphElementId::Edge(edge.id)],
            })
        }
        GraphCommand::ReplaceConnection { edge } => replace_connection(graph, edge),
        GraphCommand::Disconnect { edge } => {
            let before = graph.edges.len();
            graph.edges.retain(|candidate| candidate.id != *edge);
            if graph.edges.len() == before {
                return Err(GraphCommandError::MissingElement(GraphElementId::Edge(
                    *edge,
                )));
            }
            Ok(affected([GraphElementId::Edge(*edge)]))
        }
        GraphCommand::SetEdgeProperty {
            edge,
            property,
            value,
        } => {
            let edge = graph
                .edges
                .iter_mut()
                .find(|candidate| candidate.id == *edge)
                .ok_or(GraphCommandError::MissingElement(GraphElementId::Edge(
                    *edge,
                )))?;
            set_property(&mut edge.properties, property, value);
            Ok(affected([GraphElementId::Edge(edge.id)]))
        }
        GraphCommand::CreateVariable { variable } => {
            graph.variables.push(variable.clone());
            Ok(GraphCommandOutcome {
                created: vec![GraphElementId::Variable(variable.id)],
                affected: vec![GraphElementId::Variable(variable.id)],
            })
        }
        GraphCommand::RenameVariable { variable, name } => {
            require_variable_mut(graph, *variable)?.name = name.clone();
            Ok(affected([GraphElementId::Variable(*variable)]))
        }
        GraphCommand::SetVariableDefault { variable, value } => {
            require_variable_mut(graph, *variable)?.default_value = value.clone();
            Ok(affected([GraphElementId::Variable(*variable)]))
        }
        GraphCommand::DeleteVariable { variable } => {
            if !graph.variables.iter().any(|item| item.id == *variable) {
                return Err(GraphCommandError::MissingElement(GraphElementId::Variable(
                    *variable,
                )));
            }
            graph.variables.retain(|item| item.id != *variable);
            Ok(affected([GraphElementId::Variable(*variable)]))
        }
        GraphCommand::CreateGroup { group } => {
            graph.groups.push(group.clone());
            Ok(GraphCommandOutcome {
                created: vec![GraphElementId::Group(group.id)],
                affected: vec![GraphElementId::Group(group.id)],
            })
        }
        GraphCommand::MoveIntoGroup { group, nodes } => {
            require_nodes(graph, nodes.iter().copied())?;
            require_group(graph, *group)?;
            for candidate in &mut graph.groups {
                candidate.members.retain(|member| !nodes.contains(member));
            }
            let target = require_group_mut(graph, *group)?;
            target.members.extend(nodes.iter().copied());
            target.members.sort_unstable();
            target.members.dedup();
            let mut items = vec![GraphElementId::Group(*group)];
            items.extend(nodes.iter().copied().map(GraphElementId::Node));
            Ok(affected(items))
        }
        GraphCommand::RemoveFromGroup { group, nodes } => {
            let target = require_group_mut(graph, *group)?;
            target.members.retain(|member| !nodes.contains(member));
            let mut items = vec![GraphElementId::Group(*group)];
            items.extend(nodes.iter().copied().map(GraphElementId::Node));
            Ok(affected(items))
        }
        GraphCommand::SetGroupBounds { group, bounds } => {
            require_group_mut(graph, *group)?.bounds = *bounds;
            Ok(affected([GraphElementId::Group(*group)]))
        }
        GraphCommand::CreateNote { note } => {
            graph.notes.push(note.clone());
            Ok(GraphCommandOutcome {
                created: vec![GraphElementId::Note(note.id)],
                affected: vec![GraphElementId::Note(note.id)],
            })
        }
        GraphCommand::EditNote { note, title, text } => {
            let target = require_note_mut(graph, *note)?;
            target.title = title.clone();
            target.text = text.clone();
            Ok(affected([GraphElementId::Note(*note)]))
        }
        GraphCommand::MoveNote { note, position } => {
            require_note_mut(graph, *note)?.position = *position;
            Ok(affected([GraphElementId::Note(*note)]))
        }
        GraphCommand::ResizeNote { note, size } => {
            require_note_mut(graph, *note)?.size = *size;
            Ok(affected([GraphElementId::Note(*note)]))
        }
        GraphCommand::PasteFragment { fragment, offset } => {
            paste_fragment(graph, fragment, *offset, transaction, ordinal)
        }
    }
}

fn delete_elements(
    graph: &mut GraphDocument,
    elements: &[GraphElementId],
) -> Result<GraphCommandOutcome, GraphCommandError> {
    for element in elements {
        if !contains_element(graph, *element) {
            return Err(GraphCommandError::MissingElement(*element));
        }
    }
    let nodes = elements
        .iter()
        .filter_map(|element| match element {
            GraphElementId::Node(id) => Some(*id),
            _ => None,
        })
        .collect::<HashSet<_>>();
    let mut ports = elements
        .iter()
        .filter_map(|element| match element {
            GraphElementId::Port(id) => Some(*id),
            _ => None,
        })
        .collect::<HashSet<_>>();
    for node in &graph.nodes {
        if nodes.contains(&node.id) {
            ports.extend(node.ports.iter().map(|port| port.id));
        }
    }
    let explicit_edges = elements
        .iter()
        .filter_map(|element| match element {
            GraphElementId::Edge(id) => Some(*id),
            _ => None,
        })
        .collect::<HashSet<_>>();
    let removed_edges = graph
        .edges
        .iter()
        .filter(|edge| {
            explicit_edges.contains(&edge.id)
                || nodes.contains(&edge.from.node)
                || nodes.contains(&edge.to.node)
                || edge.from.port.is_some_and(|port| ports.contains(&port))
                || edge.to.port.is_some_and(|port| ports.contains(&port))
        })
        .map(|edge| edge.id)
        .collect::<HashSet<_>>();

    graph.nodes.retain(|node| !nodes.contains(&node.id));
    for node in &mut graph.nodes {
        node.ports.retain(|port| !ports.contains(&port.id));
        if node.parent.is_some_and(|parent| nodes.contains(&parent)) {
            node.parent = None;
        }
    }
    graph.edges.retain(|edge| !removed_edges.contains(&edge.id));
    let variables = element_ids(elements, |element| match element {
        GraphElementId::Variable(id) => Some(id),
        _ => None,
    });
    let groups = element_ids(elements, |element| match element {
        GraphElementId::Group(id) => Some(id),
        _ => None,
    });
    let notes = element_ids(elements, |element| match element {
        GraphElementId::Note(id) => Some(id),
        _ => None,
    });
    graph.variables.retain(|item| !variables.contains(&item.id));
    graph.groups.retain(|item| !groups.contains(&item.id));
    for group in &mut graph.groups {
        group.members.retain(|node| !nodes.contains(node));
    }
    graph.notes.retain(|item| !notes.contains(&item.id));

    let mut all = elements.to_vec();
    all.extend(ports.into_iter().map(GraphElementId::Port));
    all.extend(removed_edges.into_iter().map(GraphElementId::Edge));
    all.sort_unstable();
    all.dedup();
    Ok(affected(all))
}

fn replace_connection(
    graph: &mut GraphDocument,
    edge: &GraphEdge,
) -> Result<GraphCommandOutcome, GraphCommandError> {
    let mut replace_ports = HashSet::new();
    for port in [edge.from.port, edge.to.port].into_iter().flatten() {
        let (_, descriptor) =
            graph
                .port(port)
                .ok_or(GraphCommandError::MissingElement(GraphElementId::Port(
                    port,
                )))?;
        if descriptor.capacity == PortCapacity::Single {
            replace_ports.insert(port);
        }
    }
    let removed = graph
        .edges
        .iter()
        .filter(|candidate| {
            candidate.id == edge.id
                || candidate
                    .from
                    .port
                    .is_some_and(|port| replace_ports.contains(&port))
                || candidate
                    .to
                    .port
                    .is_some_and(|port| replace_ports.contains(&port))
        })
        .map(|candidate| candidate.id)
        .collect::<Vec<_>>();
    graph
        .edges
        .retain(|candidate| !removed.contains(&candidate.id));
    graph.edges.push(edge.clone());
    let mut outcome = GraphCommandOutcome {
        created: vec![GraphElementId::Edge(edge.id)],
        affected: removed.into_iter().map(GraphElementId::Edge).collect(),
    };
    outcome.affected.push(GraphElementId::Edge(edge.id));
    outcome.affected.sort_unstable();
    outcome.affected.dedup();
    Ok(outcome)
}

fn paste_fragment(
    graph: &mut GraphDocument,
    fragment: &GraphFragment,
    offset: [f32; 2],
    transaction: TransactionId,
    ordinal: usize,
) -> Result<GraphCommandOutcome, GraphCommandError> {
    if fragment.domain.key != graph.domain.key {
        return Err(GraphCommandError::DomainMismatch {
            expected: graph.domain.key.to_string(),
            actual: fragment.domain.key.to_string(),
        });
    }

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
            .and_then(|parent| node_ids.get(&parent).copied());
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

fn incident_edge_ids(graph: &GraphDocument, port: PortId) -> HashSet<EdgeId> {
    graph
        .edges
        .iter()
        .filter(|edge| edge.from.port == Some(port) || edge.to.port == Some(port))
        .map(|edge| edge.id)
        .collect()
}

fn contains_element(graph: &GraphDocument, element: GraphElementId) -> bool {
    match element {
        GraphElementId::Node(id) => graph.nodes.iter().any(|item| item.id == id),
        GraphElementId::Port(id) => graph.port(id).is_some(),
        GraphElementId::Edge(id) => graph.edges.iter().any(|item| item.id == id),
        GraphElementId::Variable(id) => graph.variables.iter().any(|item| item.id == id),
        GraphElementId::Group(id) => graph.groups.iter().any(|item| item.id == id),
        GraphElementId::Note(id) => graph.notes.iter().any(|item| item.id == id),
    }
}

fn require_nodes(
    graph: &GraphDocument,
    nodes: impl IntoIterator<Item = NodeId>,
) -> Result<(), GraphCommandError> {
    for node in nodes {
        if graph.node(node).is_none() {
            return Err(GraphCommandError::MissingElement(GraphElementId::Node(
                node,
            )));
        }
    }
    Ok(())
}

fn require_node_mut(
    graph: &mut GraphDocument,
    id: NodeId,
) -> Result<&mut GraphNode, GraphCommandError> {
    graph
        .nodes
        .iter_mut()
        .find(|node| node.id == id)
        .ok_or(GraphCommandError::MissingElement(GraphElementId::Node(id)))
}

fn require_port_mut(
    graph: &mut GraphDocument,
    node: NodeId,
    port: PortId,
) -> Result<&mut GraphPort, GraphCommandError> {
    require_node_mut(graph, node)?
        .ports
        .iter_mut()
        .find(|candidate| candidate.id == port)
        .ok_or(GraphCommandError::PortOwnership { node, port })
}

fn require_variable_mut(
    graph: &mut GraphDocument,
    id: VariableId,
) -> Result<&mut GraphVariable, GraphCommandError> {
    graph
        .variables
        .iter_mut()
        .find(|variable| variable.id == id)
        .ok_or(GraphCommandError::MissingElement(GraphElementId::Variable(
            id,
        )))
}

fn require_group(graph: &GraphDocument, id: GroupId) -> Result<(), GraphCommandError> {
    if graph.groups.iter().any(|group| group.id == id) {
        Ok(())
    } else {
        Err(GraphCommandError::MissingElement(GraphElementId::Group(id)))
    }
}

fn require_group_mut(
    graph: &mut GraphDocument,
    id: GroupId,
) -> Result<&mut GraphGroup, GraphCommandError> {
    graph
        .groups
        .iter_mut()
        .find(|group| group.id == id)
        .ok_or(GraphCommandError::MissingElement(GraphElementId::Group(id)))
}

fn require_note_mut(
    graph: &mut GraphDocument,
    id: NoteId,
) -> Result<&mut GraphNote, GraphCommandError> {
    graph
        .notes
        .iter_mut()
        .find(|note| note.id == id)
        .ok_or(GraphCommandError::MissingElement(GraphElementId::Note(id)))
}

fn set_property(
    properties: &mut crate::PropertyMap,
    property: &DescriptorKey,
    value: &Option<GraphValue>,
) {
    if let Some(value) = value {
        properties.insert(property.clone(), value.clone());
    } else {
        properties.remove(property);
    }
}

fn element_ids<T: Eq + std::hash::Hash>(
    elements: &[GraphElementId],
    map: impl Fn(GraphElementId) -> Option<T>,
) -> HashSet<T> {
    elements.iter().copied().filter_map(map).collect()
}

fn affected(elements: impl IntoIterator<Item = GraphElementId>) -> GraphCommandOutcome {
    let mut affected = elements.into_iter().collect::<Vec<_>>();
    affected.sort_unstable();
    affected.dedup();
    GraphCommandOutcome {
        created: Vec::new(),
        affected,
    }
}
