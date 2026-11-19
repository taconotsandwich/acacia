use acacia_graph::{
    DescriptorRef, GraphDiagnostic, GraphDocument, GraphEdge, GraphElementId, GraphNode, GraphPort,
    NodeKindDescriptor,
};

use super::super::keys::AnimationGraphDescriptorKeys as Keys;
use super::super::values::ValueResult;
use super::node_kind;

/// Hold `graph` to the schema before lowering reads it. Every node must be a
/// catalogued kind at its catalogued version and placement, with exactly the
/// declared ports and no undeclared property; every edge must be a pose edge
/// between two ports.
pub(in crate::graph::authoring) fn conform(graph: &GraphDocument) -> ValueResult<()> {
    for node in &graph.nodes {
        let kind = node_kind(node.kind.key.as_str()).ok_or_else(|| node_unsupported(node))?;
        if node.kind_version != kind.version {
            return Err(node_error(
                node,
                "animation3d.node_version",
                format!(
                    "node kind '{}': unsupported version {}; expected {}",
                    node.kind.key, node.kind_version, kind.version
                ),
            ));
        }
        conform_parent(graph, node, kind)?;
        conform_properties(node, kind)?;
        conform_ports(node, kind)?;
    }
    graph.edges.iter().try_for_each(conform_edge)
}

pub(in crate::graph::authoring) fn node_unsupported(node: &GraphNode) -> Box<GraphDiagnostic> {
    node_error(
        node,
        "animation3d.node_unsupported",
        format!("unsupported Animation Graph node kind '{}'", node.kind.key),
    )
}

fn conform_parent(
    graph: &GraphDocument,
    node: &GraphNode,
    kind: &NodeKindDescriptor,
) -> ValueResult<()> {
    let placed = match node.parent {
        None => kind.semantic_parents.is_empty(),
        Some(parent) => graph.node(parent).is_some_and(|parent| {
            kind.semantic_parents
                .iter()
                .any(|allowed| allowed.key == parent.kind.key)
        }),
    };
    if placed {
        return Ok(());
    }
    let placement = if kind.semantic_parents.is_empty() {
        "must not be placed inside another node"
    } else {
        "must be placed inside one of its semantic parents"
    };
    Err(node_error(
        node,
        "animation3d.node_parent",
        format!("node kind '{}' {placement}", node.kind.key),
    ))
}

fn conform_properties(node: &GraphNode, kind: &NodeKindDescriptor) -> ValueResult<()> {
    let undeclared = node.properties.keys().find(|key| {
        !kind
            .properties
            .iter()
            .any(|property| property.reference.key == **key)
    });
    match undeclared {
        None => Ok(()),
        Some(key) => Err(Box::new(
            GraphDiagnostic::error(
                "animation3d.property_unknown",
                format!("node kind '{}' declares no property '{key}'", node.kind.key),
            )
            .with_element(GraphElementId::Node(node.id))
            .with_property(DescriptorRef::new(key.clone())),
        )),
    }
}

fn conform_ports(node: &GraphNode, kind: &NodeKindDescriptor) -> ValueResult<()> {
    for (index, port) in node.ports.iter().enumerate() {
        let Some(declared) = kind
            .ports
            .iter()
            .find(|declared| declared.reference.key == port.definition.key)
        else {
            return Err(port_error(
                port,
                "animation3d.port_undeclared",
                format!(
                    "node kind '{}' declares no port '{}'",
                    node.kind.key, port.definition.key
                ),
            ));
        };
        if node.ports[..index]
            .iter()
            .any(|earlier| earlier.definition.key == port.definition.key)
        {
            return Err(port_error(
                port,
                "animation3d.port_duplicate",
                format!("port '{}' occurs more than once", port.definition.key),
            ));
        }
        if port.direction != declared.direction
            || port.data_type.key != declared.data_type.key
            || port.capacity != declared.capacity
            || port.default_value != declared.default_value
        {
            return Err(port_error(
                port,
                "animation3d.port_mismatch",
                format!(
                    "port '{}' differs from its declared direction, type, capacity, or default",
                    port.definition.key
                ),
            ));
        }
    }
    match kind.ports.iter().find(|declared| {
        !node
            .ports
            .iter()
            .any(|port| port.definition.key == declared.reference.key)
    }) {
        None => Ok(()),
        Some(missing) => Err(node_error(
            node,
            "animation3d.port_missing",
            format!(
                "node kind '{}' requires port '{}'",
                node.kind.key, missing.reference.key
            ),
        )),
    }
}

fn conform_edge(edge: &GraphEdge) -> ValueResult<()> {
    let error = |code: &str, message: String| {
        GraphDiagnostic::error(code, message).with_element(GraphElementId::Edge(edge.id))
    };
    if edge.kind.key.as_str() != Keys::EDGE_POSE {
        return Err(Box::new(error(
            "animation3d.edge_kind",
            format!("unsupported Animation Graph edge kind '{}'", edge.kind.key),
        )));
    }
    if edge.from.port.is_none() || edge.to.port.is_none() {
        return Err(Box::new(error(
            "animation3d.edge_endpoint",
            "a pose edge must connect an output port to an input port".into(),
        )));
    }
    match edge.properties.keys().next() {
        None => Ok(()),
        Some(key) => Err(Box::new(
            error(
                "animation3d.edge_property",
                format!("pose edges declare no property '{key}'"),
            )
            .with_property(DescriptorRef::new(key.clone())),
        )),
    }
}

fn node_error(node: &GraphNode, code: &str, message: String) -> Box<GraphDiagnostic> {
    Box::new(GraphDiagnostic::error(code, message).with_element(GraphElementId::Node(node.id)))
}

fn port_error(port: &GraphPort, code: &str, message: String) -> Box<GraphDiagnostic> {
    Box::new(GraphDiagnostic::error(code, message).with_element(GraphElementId::Port(port.id)))
}
