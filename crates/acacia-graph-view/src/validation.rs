use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use crate::{
    payload::{
        RawGraphViewAsset, RawGraphViewDescriptor, RawGraphViewEdge, RawGraphViewEndpoint,
        RawGraphViewGroup, RawGraphViewNode, RawGraphViewNote, RawGraphViewPort,
        RawGraphViewVariable,
    },
    GraphViewAsset, GraphViewDecodeError, GraphViewDescriptor, GraphViewEdge, GraphViewEdgeId,
    GraphViewElementId, GraphViewEndpoint, GraphViewGraphId, GraphViewGroup, GraphViewGroupId,
    GraphViewNode, GraphViewNodeId, GraphViewNote, GraphViewNoteId, GraphViewPort,
    GraphViewPortDirection, GraphViewPortId, GraphViewVariable, GraphViewVariableId,
};

const MAX_STRING_BYTES: usize = 1024 * 1024;
const MAX_COLLECTION_ITEMS: usize = 1_000_000;

impl TryFrom<RawGraphViewAsset> for GraphViewAsset {
    type Error = GraphViewDecodeError;

    fn try_from(raw: RawGraphViewAsset) -> Result<Self, Self::Error> {
        validate_payload(&raw)?;

        let graph_id = GraphViewGraphId::from_uuid(Uuid::from_bytes(raw.graph_id));
        let domain = descriptor_from_raw(raw.domain);
        let domain_version = raw.domain_version;
        let title = raw.title;
        let nodes = raw.nodes.into_iter().map(node_from_raw).collect::<Vec<_>>();
        let edges = raw.edges.into_iter().map(edge_from_raw).collect::<Vec<_>>();
        let variables = raw
            .variables
            .into_iter()
            .map(variable_from_raw)
            .collect::<Vec<_>>();
        let groups = raw
            .groups
            .into_iter()
            .map(group_from_raw)
            .collect::<Vec<_>>();
        let notes = raw.notes.into_iter().map(note_from_raw).collect::<Vec<_>>();
        let element_ids = validate_topology(&nodes, &edges, &variables, &groups, &notes)?;

        Ok(Self {
            graph_id,
            domain,
            domain_version,
            title,
            nodes,
            edges,
            variables,
            groups,
            notes,
            element_ids,
        })
    }
}

fn validate_payload(payload: &RawGraphViewAsset) -> Result<(), GraphViewDecodeError> {
    validate_id(payload.graph_id, "graph")?;
    validate_descriptor(&payload.domain, "domain")?;
    validate_string(&payload.title, "title")?;

    validate_count(payload.nodes.len(), "nodes")?;
    for node in &payload.nodes {
        validate_node(node)?;
    }

    validate_count(payload.edges.len(), "edges")?;
    for edge in &payload.edges {
        validate_edge(edge)?;
    }

    validate_count(payload.variables.len(), "variables")?;
    for variable in &payload.variables {
        validate_variable(variable)?;
    }

    validate_count(payload.groups.len(), "groups")?;
    for group in &payload.groups {
        validate_group(group)?;
    }

    validate_count(payload.notes.len(), "notes")?;
    for note in &payload.notes {
        validate_note(note)?;
    }
    Ok(())
}

fn validate_node(node: &RawGraphViewNode) -> Result<(), GraphViewDecodeError> {
    validate_id(node.id, "node")?;
    validate_descriptor(&node.descriptor, "node")?;
    validate_string(&node.category, "node category")?;
    validate_optional_string(node.icon.as_deref(), "node icon")?;
    validate_optional_string(node.summary.as_deref(), "node summary")?;
    validate_position(node.position, "node position")?;
    validate_size(node.size, "node size")?;
    if let Some(parent) = node.parent {
        validate_id(parent, "node parent")?;
    }

    validate_count(node.ports.len(), "node ports")?;
    for port in &node.ports {
        validate_port(port)?;
    }
    Ok(())
}

fn validate_port(port: &RawGraphViewPort) -> Result<(), GraphViewDecodeError> {
    validate_id(port.id, "port")?;
    validate_descriptor(&port.descriptor, "port")?;
    validate_descriptor(&port.data_type, "port data type")?;
    validate_optional_string(port.value_preview.as_deref(), "port value preview")
}

fn validate_edge(edge: &RawGraphViewEdge) -> Result<(), GraphViewDecodeError> {
    validate_id(edge.id, "edge")?;
    validate_descriptor(&edge.descriptor, "edge")?;
    validate_endpoint_id(&edge.from, "edge from")?;
    validate_endpoint_id(&edge.to, "edge to")
}

fn validate_variable(variable: &RawGraphViewVariable) -> Result<(), GraphViewDecodeError> {
    validate_id(variable.id, "variable")?;
    validate_string(&variable.name, "variable name")?;
    validate_descriptor(&variable.data_type, "variable data type")?;
    validate_optional_string(variable.value_preview.as_deref(), "variable value preview")
}

fn validate_group(group: &RawGraphViewGroup) -> Result<(), GraphViewDecodeError> {
    validate_id(group.id, "group")?;
    validate_string(&group.title, "group title")?;
    validate_rect(group.bounds, "group bounds")?;
    validate_count(group.members.len(), "group members")?;
    for member in &group.members {
        validate_id(*member, "group member")?;
    }
    Ok(())
}

fn validate_note(note: &RawGraphViewNote) -> Result<(), GraphViewDecodeError> {
    validate_id(note.id, "note")?;
    validate_optional_string(note.title.as_deref(), "note title")?;
    validate_string(&note.text, "note text")?;
    validate_position(note.position, "note position")?;
    validate_size(note.size, "note size")
}

fn validate_endpoint_id(
    endpoint: &RawGraphViewEndpoint,
    field: &'static str,
) -> Result<(), GraphViewDecodeError> {
    validate_id(endpoint.node, field)?;
    if let Some(port) = endpoint.port {
        validate_id(port, field)?;
    }
    Ok(())
}

fn validate_descriptor(
    descriptor: &RawGraphViewDescriptor,
    field: &'static str,
) -> Result<(), GraphViewDecodeError> {
    validate_string(&descriptor.key, field)?;
    if descriptor.key.is_empty()
        || descriptor.key.trim() != descriptor.key
        || descriptor.key.chars().any(char::is_control)
    {
        return Err(GraphViewDecodeError::InvalidDescriptorKey {
            field,
            key: descriptor.key.clone(),
        });
    }
    validate_string(&descriptor.label, field)?;
    if descriptor
        .color
        .is_some_and(|color| !color.iter().all(|component| component.is_finite()))
    {
        return Err(GraphViewDecodeError::InvalidColor { field });
    }
    Ok(())
}

fn validate_string(value: &str, field: &'static str) -> Result<(), GraphViewDecodeError> {
    if value.len() > MAX_STRING_BYTES {
        Err(GraphViewDecodeError::StringTooLong {
            field,
            actual: value.len(),
            maximum: MAX_STRING_BYTES,
        })
    } else {
        Ok(())
    }
}

fn validate_optional_string(
    value: Option<&str>,
    field: &'static str,
) -> Result<(), GraphViewDecodeError> {
    value.map_or(Ok(()), |value| validate_string(value, field))
}

fn validate_count(count: usize, field: &'static str) -> Result<(), GraphViewDecodeError> {
    if count > MAX_COLLECTION_ITEMS {
        Err(GraphViewDecodeError::TooManyItems {
            field,
            actual: count,
            maximum: MAX_COLLECTION_ITEMS,
        })
    } else {
        Ok(())
    }
}

fn validate_id(value: [u8; 16], field: &'static str) -> Result<(), GraphViewDecodeError> {
    if value == [0; 16] {
        Err(GraphViewDecodeError::NilId { field })
    } else {
        Ok(())
    }
}

fn validate_position(value: [f32; 2], field: &'static str) -> Result<(), GraphViewDecodeError> {
    if value.iter().all(|component| component.is_finite()) {
        Ok(())
    } else {
        Err(GraphViewDecodeError::InvalidGeometry { field })
    }
}

fn validate_size(value: [f32; 2], field: &'static str) -> Result<(), GraphViewDecodeError> {
    if value
        .iter()
        .all(|component| component.is_finite() && *component >= 0.0)
    {
        Ok(())
    } else {
        Err(GraphViewDecodeError::InvalidGeometry { field })
    }
}

fn validate_rect(value: [f32; 4], field: &'static str) -> Result<(), GraphViewDecodeError> {
    if value.iter().all(|component| component.is_finite()) && value[2] >= 0.0 && value[3] >= 0.0 {
        Ok(())
    } else {
        Err(GraphViewDecodeError::InvalidGeometry { field })
    }
}

fn descriptor_from_raw(raw: RawGraphViewDescriptor) -> GraphViewDescriptor {
    GraphViewDescriptor {
        key: raw.key,
        label: raw.label,
        color: raw.color,
    }
}

fn port_from_raw(raw: RawGraphViewPort) -> GraphViewPort {
    GraphViewPort {
        id: GraphViewPortId::from_uuid(Uuid::from_bytes(raw.id)),
        descriptor: descriptor_from_raw(raw.descriptor),
        data_type: descriptor_from_raw(raw.data_type),
        direction: raw.direction,
        capacity: raw.capacity,
        order: raw.order,
        value_preview: raw.value_preview,
    }
}

fn node_from_raw(raw: RawGraphViewNode) -> GraphViewNode {
    GraphViewNode {
        id: GraphViewNodeId::from_uuid(Uuid::from_bytes(raw.id)),
        descriptor: descriptor_from_raw(raw.descriptor),
        category: raw.category,
        icon: raw.icon,
        summary: raw.summary,
        position: raw.position,
        size: raw.size,
        parent: raw
            .parent
            .map(Uuid::from_bytes)
            .map(GraphViewNodeId::from_uuid),
        ports: raw.ports.into_iter().map(port_from_raw).collect(),
    }
}

fn endpoint_from_raw(raw: RawGraphViewEndpoint) -> GraphViewEndpoint {
    GraphViewEndpoint {
        node: GraphViewNodeId::from_uuid(Uuid::from_bytes(raw.node)),
        port: raw
            .port
            .map(Uuid::from_bytes)
            .map(GraphViewPortId::from_uuid),
    }
}

fn edge_from_raw(raw: RawGraphViewEdge) -> GraphViewEdge {
    GraphViewEdge {
        id: GraphViewEdgeId::from_uuid(Uuid::from_bytes(raw.id)),
        descriptor: descriptor_from_raw(raw.descriptor),
        from: endpoint_from_raw(raw.from),
        to: endpoint_from_raw(raw.to),
        order: raw.order,
    }
}

fn variable_from_raw(raw: RawGraphViewVariable) -> GraphViewVariable {
    GraphViewVariable {
        id: GraphViewVariableId::from_uuid(Uuid::from_bytes(raw.id)),
        name: raw.name,
        data_type: descriptor_from_raw(raw.data_type),
        scope: raw.scope,
        order: raw.order,
        value_preview: raw.value_preview,
    }
}

fn group_from_raw(raw: RawGraphViewGroup) -> GraphViewGroup {
    GraphViewGroup {
        id: GraphViewGroupId::from_uuid(Uuid::from_bytes(raw.id)),
        title: raw.title,
        bounds: raw.bounds,
        members: raw
            .members
            .into_iter()
            .map(Uuid::from_bytes)
            .map(GraphViewNodeId::from_uuid)
            .collect(),
    }
}

fn note_from_raw(raw: RawGraphViewNote) -> GraphViewNote {
    GraphViewNote {
        id: GraphViewNoteId::from_uuid(Uuid::from_bytes(raw.id)),
        title: raw.title,
        text: raw.text,
        position: raw.position,
        size: raw.size,
    }
}

fn validate_topology(
    nodes: &[GraphViewNode],
    edges: &[GraphViewEdge],
    variables: &[GraphViewVariable],
    groups: &[GraphViewGroup],
    notes: &[GraphViewNote],
) -> Result<HashSet<GraphViewElementId>, GraphViewDecodeError> {
    let mut element_ids = HashSet::new();
    let mut node_ids = HashSet::new();
    let mut port_owners = HashMap::new();
    let mut port_directions = HashMap::new();

    for node in nodes {
        insert_element(&mut element_ids, GraphViewElementId::Node(node.id))?;
        node_ids.insert(node.id);
        for port in &node.ports {
            insert_element(&mut element_ids, GraphViewElementId::Port(port.id))?;
            port_owners.insert(port.id, node.id);
            port_directions.insert(port.id, port.direction);
        }
    }
    for node in nodes {
        if let Some(parent) = node.parent {
            if parent == node.id || !node_ids.contains(&parent) {
                return Err(GraphViewDecodeError::InvalidReference {
                    field: "node parent",
                    id: parent.uuid(),
                });
            }
        }
    }

    for edge in edges {
        insert_element(&mut element_ids, GraphViewElementId::Edge(edge.id))?;
        validate_endpoint(edge.from, "edge from", &node_ids, &port_owners)?;
        validate_endpoint(edge.to, "edge to", &node_ids, &port_owners)?;
        match (edge.from.port, edge.to.port) {
            (Some(from), Some(to)) => {
                if port_directions.get(&from) != Some(&GraphViewPortDirection::Output) {
                    return Err(GraphViewDecodeError::InvalidReference {
                        field: "edge output port",
                        id: from.uuid(),
                    });
                }
                if port_directions.get(&to) != Some(&GraphViewPortDirection::Input) {
                    return Err(GraphViewDecodeError::InvalidReference {
                        field: "edge input port",
                        id: to.uuid(),
                    });
                }
            }
            (None, None) => {}
            (Some(port), None) | (None, Some(port)) => {
                return Err(GraphViewDecodeError::InvalidReference {
                    field: "mixed edge endpoint",
                    id: port.uuid(),
                });
            }
        }
    }

    for variable in variables {
        insert_element(&mut element_ids, GraphViewElementId::Variable(variable.id))?;
    }
    for group in groups {
        insert_element(&mut element_ids, GraphViewElementId::Group(group.id))?;
        let mut members = HashSet::new();
        for member in &group.members {
            if !node_ids.contains(member) || !members.insert(*member) {
                return Err(GraphViewDecodeError::InvalidReference {
                    field: "group member",
                    id: member.uuid(),
                });
            }
        }
    }
    for note in notes {
        insert_element(&mut element_ids, GraphViewElementId::Note(note.id))?;
    }
    Ok(element_ids)
}

fn insert_element(
    elements: &mut HashSet<GraphViewElementId>,
    element: GraphViewElementId,
) -> Result<(), GraphViewDecodeError> {
    if elements.insert(element) {
        Ok(())
    } else {
        Err(GraphViewDecodeError::DuplicateElementId { id: element.uuid() })
    }
}

fn validate_endpoint(
    endpoint: GraphViewEndpoint,
    field: &'static str,
    node_ids: &HashSet<GraphViewNodeId>,
    port_owners: &HashMap<GraphViewPortId, GraphViewNodeId>,
) -> Result<(), GraphViewDecodeError> {
    if !node_ids.contains(&endpoint.node) {
        return Err(GraphViewDecodeError::InvalidReference {
            field,
            id: endpoint.node.uuid(),
        });
    }
    if let Some(port) = endpoint.port {
        if port_owners.get(&port) != Some(&endpoint.node) {
            return Err(GraphViewDecodeError::InvalidReference {
                field,
                id: port.uuid(),
            });
        }
    }
    Ok(())
}
