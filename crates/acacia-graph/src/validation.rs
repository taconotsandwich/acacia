use std::collections::{HashMap, HashSet};

use acacia_api_desc::DescriptorRef;
use uuid::Uuid;

use crate::descriptor::validate_descriptor_ref;
use crate::value::opaque_value_is_finite;
use crate::{
    DiagnosticSeverity, GRAPH_FORMAT_VERSION, GraphDiagnostic, GraphDiagnostics, GraphDocument,
    GraphElementId, GraphValue, PortCapacity, PortDirection, PortId,
};

#[derive(Debug, thiserror::Error)]
#[error("graph core validation failed with {error_count} error(s)")]
pub struct GraphValidationError {
    pub error_count: usize,
    pub diagnostics: GraphDiagnostics,
}

pub fn validate_core_result(graph: &GraphDocument) -> Result<(), GraphValidationError> {
    let diagnostics = validate_core(graph);
    let error_count = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
        .count();
    if error_count == 0 {
        Ok(())
    } else {
        Err(GraphValidationError {
            error_count,
            diagnostics,
        })
    }
}

pub fn validate_core(graph: &GraphDocument) -> GraphDiagnostics {
    let mut out = GraphDiagnostics::new();
    if graph.format_version != GRAPH_FORMAT_VERSION {
        out.push(GraphDiagnostic::error(
            "graph.unsupported_format",
            format!(
                "graph document: unsupported version {}; expected {GRAPH_FORMAT_VERSION}",
                graph.format_version
            ),
        ));
    }
    if graph.id.is_nil() {
        out.push(GraphDiagnostic::error(
            "graph.nil_id",
            "graph_id must not be nil",
        ));
    }
    validate_ref(&graph.domain, "graph domain", None, &mut out);

    let mut identities = HashMap::<Uuid, &'static str>::new();
    let mut node_ids = HashSet::new();
    let mut port_owner = HashMap::new();
    let mut port_direction = HashMap::new();
    let mut port_capacity = HashMap::new();
    let mut variable_ids = HashSet::new();

    for node in &graph.nodes {
        register_identity(
            node.id.uuid(),
            "node",
            GraphElementId::Node(node.id),
            &mut identities,
            &mut out,
        );
        node_ids.insert(node.id);
        validate_ref(
            &node.kind,
            "node kind",
            Some(GraphElementId::Node(node.id)),
            &mut out,
        );
        if !node.position.iter().all(|value| value.is_finite()) {
            invalid_number(GraphElementId::Node(node.id), "position", &mut out);
        }
        if let Some(size) = node.authored_size
            && !size.iter().all(|value| value.is_finite() && *value >= 0.0)
        {
            invalid_number(GraphElementId::Node(node.id), "authored_size", &mut out);
        }
        validate_property_values(
            node.properties.values(),
            GraphElementId::Node(node.id),
            &mut out,
        );
        validate_extensions(&node.extensions, GraphElementId::Node(node.id), &mut out);

        for port in &node.ports {
            register_identity(
                port.id.uuid(),
                "port",
                GraphElementId::Port(port.id),
                &mut identities,
                &mut out,
            );
            if port_owner.insert(port.id, node.id).is_some() {
                out.push(
                    GraphDiagnostic::error(
                        "graph.duplicate_port_id",
                        format!("port id {} occurs more than once", port.id),
                    )
                    .with_element(GraphElementId::Port(port.id)),
                );
            }
            port_direction.insert(port.id, port.direction);
            port_capacity.insert(port.id, port.capacity);
            validate_ref(
                &port.definition,
                "port definition",
                Some(GraphElementId::Port(port.id)),
                &mut out,
            );
            validate_ref(
                &port.data_type,
                "port data type",
                Some(GraphElementId::Port(port.id)),
                &mut out,
            );
            if let Some(value) = &port.default_value {
                validate_value(value, GraphElementId::Port(port.id), &mut out);
            }
            validate_extensions(&port.extensions, GraphElementId::Port(port.id), &mut out);
        }
    }

    for node in &graph.nodes {
        if let Some(parent) = node.parent
            && (parent == node.id || !node_ids.contains(&parent))
        {
            out.push(
                GraphDiagnostic::error(
                    "graph.invalid_parent",
                    format!("node {} references invalid parent {parent}", node.id),
                )
                .with_element(GraphElementId::Node(node.id)),
            );
        }
    }

    let mut connection_counts = HashMap::<PortId, usize>::new();
    for edge in &graph.edges {
        register_identity(
            edge.id.uuid(),
            "edge",
            GraphElementId::Edge(edge.id),
            &mut identities,
            &mut out,
        );
        validate_ref(
            &edge.kind,
            "edge kind",
            Some(GraphElementId::Edge(edge.id)),
            &mut out,
        );
        validate_property_values(
            edge.properties.values(),
            GraphElementId::Edge(edge.id),
            &mut out,
        );
        validate_extensions(&edge.extensions, GraphElementId::Edge(edge.id), &mut out);

        let from_valid =
            validate_endpoint(edge.from, "from", edge.id, &node_ids, &port_owner, &mut out);
        let to_valid = validate_endpoint(edge.to, "to", edge.id, &node_ids, &port_owner, &mut out);
        match (edge.from.port, edge.to.port) {
            (Some(from), Some(to)) if from_valid && to_valid => {
                if port_direction.get(&from) != Some(&PortDirection::Output)
                    || port_direction.get(&to) != Some(&PortDirection::Input)
                {
                    out.push(
                        GraphDiagnostic::error(
                            "graph.port_direction",
                            "port edge must run from an output port to an input port",
                        )
                        .with_element(GraphElementId::Edge(edge.id)),
                    );
                }
                *connection_counts.entry(from).or_default() += 1;
                *connection_counts.entry(to).or_default() += 1;
            }
            (None, None) => {}
            (Some(_), None) | (None, Some(_)) => out.push(
                GraphDiagnostic::error(
                    "graph.mixed_endpoint_kind",
                    "an edge must connect two ports or two node boundaries",
                )
                .with_element(GraphElementId::Edge(edge.id)),
            ),
            _ => {}
        }
    }

    for (port, count) in connection_counts {
        match port_capacity.get(&port).copied() {
            Some(PortCapacity::None) if count > 0 => out.push(
                GraphDiagnostic::error(
                    "graph.port_capacity_none",
                    format!("port {port} does not accept connections"),
                )
                .with_element(GraphElementId::Port(port)),
            ),
            Some(PortCapacity::Single) if count > 1 => out.push(
                GraphDiagnostic::error(
                    "graph.port_capacity_single",
                    format!("port {port} has {count} connections but accepts one"),
                )
                .with_element(GraphElementId::Port(port)),
            ),
            _ => {}
        }
    }

    for variable in &graph.variables {
        register_identity(
            variable.id.uuid(),
            "variable",
            GraphElementId::Variable(variable.id),
            &mut identities,
            &mut out,
        );
        variable_ids.insert(variable.id);
        validate_ref(
            &variable.data_type,
            "variable data type",
            Some(GraphElementId::Variable(variable.id)),
            &mut out,
        );
        if let Some(value) = &variable.default_value {
            validate_value(value, GraphElementId::Variable(variable.id), &mut out);
        }
        validate_extensions(
            &variable.extensions,
            GraphElementId::Variable(variable.id),
            &mut out,
        );
    }

    let mut grouped_nodes = HashSet::new();
    for group in &graph.groups {
        register_identity(
            group.id.uuid(),
            "group",
            GraphElementId::Group(group.id),
            &mut identities,
            &mut out,
        );
        if !group.bounds.iter().all(|value| value.is_finite())
            || group.bounds[2] < 0.0
            || group.bounds[3] < 0.0
        {
            invalid_number(GraphElementId::Group(group.id), "bounds", &mut out);
        }
        for member in &group.members {
            if !node_ids.contains(member) || !grouped_nodes.insert(*member) {
                out.push(
                    GraphDiagnostic::error(
                        "graph.invalid_group_member",
                        format!("group {} has invalid or repeated member {member}", group.id),
                    )
                    .with_element(GraphElementId::Group(group.id)),
                );
            }
        }
        validate_extensions(&group.extensions, GraphElementId::Group(group.id), &mut out);
    }

    for note in &graph.notes {
        register_identity(
            note.id.uuid(),
            "note",
            GraphElementId::Note(note.id),
            &mut identities,
            &mut out,
        );
        if !note.position.iter().all(|value| value.is_finite())
            || !note
                .size
                .iter()
                .all(|value| value.is_finite() && *value >= 0.0)
        {
            invalid_number(GraphElementId::Note(note.id), "geometry", &mut out);
        }
        validate_extensions(&note.extensions, GraphElementId::Note(note.id), &mut out);
    }

    for value in graph.settings.values() {
        if !value.is_finite() {
            out.push(GraphDiagnostic::error(
                "graph.non_finite_value",
                "graph settings must contain only finite numbers",
            ));
        }
    }
    for value in graph.extensions.values() {
        if !opaque_value_is_finite(value) {
            out.push(GraphDiagnostic::error(
                "graph.non_finite_extension",
                "graph extension contains a non-finite number",
            ));
        }
    }

    // Referenced values are validated after every identity set has been built.
    for value in graph.settings.values().chain(
        graph
            .nodes
            .iter()
            .flat_map(|node| {
                node.properties.values().chain(
                    node.ports
                        .iter()
                        .filter_map(|port| port.default_value.as_ref()),
                )
            })
            .chain(graph.edges.iter().flat_map(|edge| edge.properties.values()))
            .chain(
                graph
                    .variables
                    .iter()
                    .filter_map(|variable| variable.default_value.as_ref()),
            ),
    ) {
        validate_references(value, &node_ids, &variable_ids, &mut out);
    }

    out
}

fn register_identity(
    uuid: Uuid,
    kind: &'static str,
    element: GraphElementId,
    identities: &mut HashMap<Uuid, &'static str>,
    out: &mut GraphDiagnostics,
) {
    if uuid.is_nil() {
        out.push(
            GraphDiagnostic::error("graph.nil_element_id", format!("{kind} id must not be nil"))
                .with_element(element),
        );
    }
    if let Some(previous) = identities.insert(uuid, kind) {
        out.push(
            GraphDiagnostic::error(
                "graph.duplicate_element_id",
                format!("{kind} id {uuid} is already used by a {previous}"),
            )
            .with_element(element),
        );
    }
}

fn validate_ref(
    reference: &DescriptorRef,
    label: &str,
    element: Option<GraphElementId>,
    out: &mut GraphDiagnostics,
) {
    if let Err(error) = validate_descriptor_ref(reference) {
        let mut diagnostic = GraphDiagnostic::error(
            "graph.descriptor_id_mismatch",
            format!("{label} has an invalid stable descriptor identity: {error}"),
        );
        diagnostic.element = element;
        out.push(diagnostic);
    }
}

fn validate_endpoint(
    endpoint: crate::GraphEndpoint,
    label: &str,
    edge: crate::EdgeId,
    nodes: &HashSet<crate::NodeId>,
    port_owner: &HashMap<PortId, crate::NodeId>,
    out: &mut GraphDiagnostics,
) -> bool {
    if !nodes.contains(&endpoint.node) {
        out.push(
            GraphDiagnostic::error(
                "graph.missing_endpoint_node",
                format!(
                    "edge {edge} {label} endpoint references missing node {}",
                    endpoint.node
                ),
            )
            .with_element(GraphElementId::Edge(edge)),
        );
        return false;
    }
    if let Some(port) = endpoint.port
        && port_owner.get(&port) != Some(&endpoint.node)
    {
        out.push(
            GraphDiagnostic::error(
                "graph.invalid_endpoint_port",
                format!(
                    "edge {edge} {label} port {port} does not belong to node {}",
                    endpoint.node
                ),
            )
            .with_element(GraphElementId::Edge(edge)),
        );
        return false;
    }
    true
}

fn validate_property_values<'a>(
    values: impl IntoIterator<Item = &'a GraphValue>,
    element: GraphElementId,
    out: &mut GraphDiagnostics,
) {
    for value in values {
        validate_value(value, element, out);
    }
}

fn validate_value(value: &GraphValue, element: GraphElementId, out: &mut GraphDiagnostics) {
    if !value.is_finite() {
        out.push(
            GraphDiagnostic::error(
                "graph.non_finite_value",
                "graph values must contain only finite numbers",
            )
            .with_element(element),
        );
    }
}

fn validate_extensions(
    extensions: &crate::OpaqueTable,
    element: GraphElementId,
    out: &mut GraphDiagnostics,
) {
    if extensions
        .values()
        .any(|value| !opaque_value_is_finite(value))
    {
        out.push(
            GraphDiagnostic::error(
                "graph.non_finite_extension",
                "extension data must contain only finite numbers",
            )
            .with_element(element),
        );
    }
}

fn invalid_number(element: GraphElementId, field: &str, out: &mut GraphDiagnostics) {
    out.push(
        GraphDiagnostic::error(
            "graph.invalid_geometry",
            format!("{field} must contain finite, non-negative sizes"),
        )
        .with_element(element),
    );
}

fn validate_references(
    value: &GraphValue,
    nodes: &HashSet<crate::NodeId>,
    variables: &HashSet<crate::VariableId>,
    out: &mut GraphDiagnostics,
) {
    match value {
        GraphValue::Node(id) if !id.is_nil() && !nodes.contains(id) => {
            out.push(GraphDiagnostic::error(
                "graph.missing_node_reference",
                format!("graph value references missing node {id}"),
            ))
        }
        GraphValue::Variable(id) if !id.is_nil() && !variables.contains(id) => {
            out.push(GraphDiagnostic::error(
                "graph.missing_variable_reference",
                format!("graph value references missing variable {id}"),
            ))
        }
        GraphValue::List(list) => {
            for item in &list.values {
                validate_references(item, nodes, variables, out);
            }
        }
        GraphValue::Map(map) => {
            for item in map.values.values() {
                validate_references(item, nodes, variables, out);
            }
        }
        _ => {}
    }
}
