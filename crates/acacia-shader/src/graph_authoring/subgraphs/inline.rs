//! Inlines one Subgraph node: copies the part of its subgraph's body that
//! the outputs the graph reads depend on, with a boundary node at each value
//! port of the interface, so values convert to the types the subgraph
//! declared just as they would at a node's port.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};

use acacia_core::AssetId;
use acacia_core::PortCapacity;
use acacia_core::PortDirection;
use acacia_graph::{
    EdgeId, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphEdge, GraphElementId, GraphEndpoint, GraphNode,
    GraphPort, GraphValue, NodeId, OpaqueTable, PortId, PropertyMap, VariableId, descriptor,
};

use super::origins::{Origins, derived_id};
use super::{Interface, InterfacePort, check_default, port_name};
use crate::graph_authoring::ShaderGraphDescriptorKeys as Keys;
use crate::graph_authoring::lowering::boundary::{NODE_BOUNDARY, PORT_BOUNDARY_INPUT, PORT_BOUNDARY_OUTPUT};
use crate::graph_authoring::lowering::nodes::property;
use crate::graph_compiler::PortType;

/// What a body element's copy is, in the id it derives from the element.
const COPY: u8 = 0;
const BOUNDARY_NODE: u8 = 1;
const BOUNDARY_INPUT: u8 = 2;
const BOUNDARY_OUTPUT: u8 = 3;

/// The subgraph a Subgraph node uses, with every subgraph it uses in turn
/// already inlined.
pub(super) struct Instance<'s> {
    pub(super) asset: AssetId,
    pub(super) interface: Interface,
    pub(super) body: Cow<'s, GraphDocument>,
}

/// Replaces the Subgraph node `node` in `flat` with what it computes.
/// Leaves `flat` as it was when anything is wrong, and says what.
pub(super) fn inline(
    flat: &mut GraphDocument,
    node: &GraphNode,
    instance: &Instance<'_>,
    origins: &mut Origins,
    diagnostics: &mut GraphDiagnostics,
) {
    let mut errors = GraphDiagnostics::new();
    let ports = instance_ports(node, instance, &mut errors);
    let feeds = input_edges(flat, node.id, &ports, &mut errors);
    let consumed = consumed_outputs(flat, node.id, &ports, &mut errors);
    if errors.has_errors() {
        diagnostics.extend(errors);
        return;
    }

    let copy = copy_body(node, instance, &ports, &feeds, &consumed, &mut errors);
    if errors.has_errors() {
        diagnostics.extend(errors);
        return;
    }
    let context = format!("in subgraph {}: ", instance.asset);
    for copied in &copy.nodes {
        origins.insert(GraphElementId::Node(copied.id), node.id, &context);
        for port in &copied.ports {
            origins.insert(GraphElementId::Port(port.id), node.id, &context);
        }
    }
    for edge in &copy.edges {
        origins.insert(GraphElementId::Edge(edge.id), node.id, &context);
    }

    flat.nodes.retain(|other| other.id != node.id);
    flat.nodes.extend(copy.nodes);
    flat.edges.retain(|edge| edge.to.node != node.id);
    flat.edges.extend(copy.feeds);
    flat.edges.extend(copy.edges);
    for edge in &mut flat.edges {
        if edge.from.node != node.id {
            continue;
        }
        let output = edge
            .from
            .port
            .and_then(|id| ports.output(id))
            .and_then(|name| copy.outputs.get(name));
        if let Some(from) = output {
            edge.from = *from;
        }
    }
}

/// The ports of a Subgraph node, each with the interface port it is.
struct InstancePorts<'n> {
    inputs: Vec<(&'n GraphPort, &'n str)>,
    outputs: Vec<(&'n GraphPort, &'n str)>,
}

impl InstancePorts<'_> {
    fn input(&self, id: PortId) -> Option<(&GraphPort, &str)> {
        self.inputs
            .iter()
            .find(|(port, _)| port.id == id)
            .map(|(port, name)| (*port, *name))
    }

    fn output(&self, id: PortId) -> Option<&str> {
        self.outputs
            .iter()
            .find(|(port, _)| port.id == id)
            .map(|(_, name)| *name)
    }

    fn input_default(&self, name: &str) -> Option<&GraphValue> {
        self.inputs
            .iter()
            .find(|(_, input)| *input == name)
            .and_then(|(port, _)| port.default_value.as_ref())
    }
}

fn instance_ports<'n>(
    node: &'n GraphNode,
    instance: &Instance<'_>,
    errors: &mut GraphDiagnostics,
) -> InstancePorts<'n> {
    let mut ports = InstancePorts {
        inputs: Vec::new(),
        outputs: Vec::new(),
    };
    for port in &node.ports {
        let key = port.definition.key.as_str();
        let error = |code: &str, message: String| {
            GraphDiagnostic::error(code, message).with_element(GraphElementId::Port(port.id))
        };
        let (side, found, list) = match port.direction {
            PortDirection::Input => (
                "input",
                port_name(key, Keys::PORT_SUBGRAPH_INPUT_PREFIX)
                    .and_then(|name| Some((name, instance.interface.input(name)?))),
                &mut ports.inputs,
            ),
            PortDirection::Output => (
                "output",
                port_name(key, Keys::PORT_SUBGRAPH_OUTPUT_PREFIX)
                    .and_then(|name| Some((name, instance.interface.output(name)?))),
                &mut ports.outputs,
            ),
        };
        let Some((name, interface_port)) =
            found.filter(|(_, interface_port)| interface_port.data_type.key == port.data_type.key)
        else {
            errors.push(error(
                "shader.subgraph_port",
                format!(
                    "port '{key}' of type '{}' is no {side} of subgraph {}",
                    port.data_type.key, instance.asset
                ),
            ));
            continue;
        };
        if list.iter().any(|(_, used)| *used == name) {
            errors.push(error(
                "shader.port_duplicate",
                format!("subgraph {side} '{name}' has more than one port"),
            ));
            continue;
        }
        if let Some(value) = &port.default_value {
            let reason = match (port.direction, interface_port.ty) {
                (PortDirection::Output, _) => Some("Shader Graph output ports cannot have default values".to_owned()),
                (PortDirection::Input, PortType::Texture2D) => {
                    Some("Texture2D port defaults are unsupported; connect a texture".to_owned())
                }
                (PortDirection::Input, ty) => check_default(value, ty)
                    .err()
                    .map(|reason| format!("port default {reason}")),
            };
            if let Some(reason) = reason {
                errors.push(error("shader.port_default", reason));
                continue;
            }
        }
        list.push((port, name));
    }
    ports
}

/// The edge into each connected input of the Subgraph node `node`, by input
/// name.
fn input_edges(
    flat: &GraphDocument,
    node: NodeId,
    ports: &InstancePorts<'_>,
    errors: &mut GraphDiagnostics,
) -> HashMap<String, GraphEdge> {
    let mut edges = flat
        .edges
        .iter()
        .filter(|edge| edge.to.node == node)
        .collect::<Vec<_>>();
    edges.sort_by_key(|edge| edge.id);
    let mut feeds = HashMap::<String, GraphEdge>::new();
    for edge in edges {
        let error = |code: &str, message: String| {
            GraphDiagnostic::error(code, message).with_element(GraphElementId::Edge(edge.id))
        };
        if edge.kind.key.as_str() != Keys::EDGE_VALUE {
            errors.push(error(
                "shader.edge_kind",
                format!("unsupported Shader Graph edge kind '{}'", edge.kind.key),
            ));
            continue;
        }
        let Some((port, name)) = edge.to.port.and_then(|id| ports.input(id)) else {
            errors.push(error(
                "shader.edge_target",
                "edge target is not an input of the Subgraph node".to_owned(),
            ));
            continue;
        };
        if let Some(first) = feeds.get(name) {
            errors.push(
                GraphDiagnostic::error(
                    "shader.input_multiple",
                    format!(
                        "input already has incoming edge {}; Shader Graph inputs are single-valued",
                        first.id
                    ),
                )
                .with_element(GraphElementId::Port(port.id)),
            );
            continue;
        }
        feeds.insert(name.to_owned(), edge.clone());
    }
    feeds
}

/// The names of the outputs of the Subgraph node `node` that something reads.
fn consumed_outputs(
    flat: &GraphDocument,
    node: NodeId,
    ports: &InstancePorts<'_>,
    errors: &mut GraphDiagnostics,
) -> BTreeSet<String> {
    let mut consumed = BTreeSet::new();
    for edge in flat.edges.iter().filter(|edge| edge.from.node == node) {
        match edge.from.port.and_then(|id| ports.output(id)) {
            Some(name) => {
                consumed.insert(name.to_owned());
            }
            None => errors.push(
                GraphDiagnostic::error(
                    "shader.edge_source",
                    "edge source is not an output of the Subgraph node",
                )
                .with_element(GraphElementId::Edge(edge.id)),
            ),
        }
    }
    consumed
}

/// What a Subgraph node becomes.
struct BodyCopy {
    /// Copied body nodes and boundary nodes.
    nodes: Vec<GraphNode>,
    /// Copied body edges.
    edges: Vec<GraphEdge>,
    /// The edges into the Subgraph node, now into the boundaries.
    feeds: Vec<GraphEdge>,
    /// Where each consumed output is read from now, by name.
    outputs: HashMap<String, GraphEndpoint>,
}

fn copy_body(
    node: &GraphNode,
    instance: &Instance<'_>,
    ports: &InstancePorts<'_>,
    feeds: &HashMap<String, GraphEdge>,
    consumed: &BTreeSet<String>,
    errors: &mut GraphDiagnostics,
) -> BodyCopy {
    let owner = node.id;
    let body = instance.body.as_ref();
    let interface = &instance.interface;
    let outputs = interface
        .outputs
        .iter()
        .filter(|(_, output)| consumed.contains(&output.name))
        .collect::<Vec<_>>();
    let reached = reached_nodes(body, interface.output_node, &outputs);
    let input_nodes = body
        .nodes
        .iter()
        .filter(|body_node| reached.contains(&body_node.id) && body_node.kind.key.as_str() == Keys::NODE_SUBGRAPH_INPUT)
        .filter_map(|body_node| match property(body_node, Keys::PROPERTY_VARIABLE) {
            Some(GraphValue::Variable(variable)) => Some((body_node.id, *variable)),
            _ => None,
        })
        .collect::<HashMap<NodeId, VariableId>>();

    let mut copy = BodyCopy {
        nodes: body
            .nodes
            .iter()
            .filter(|body_node| reached.contains(&body_node.id) && !input_nodes.contains_key(&body_node.id))
            .map(|body_node| copied_node(owner, body_node))
            .collect(),
        edges: Vec::new(),
        feeds: Vec::new(),
        outputs: HashMap::new(),
    };

    // Where the body reads each input it reads: a boundary for a value, the
    // connected texture itself for a texture.
    let mut input_sources = HashMap::new();
    for (variable, input) in &interface.inputs {
        if !input_nodes.values().any(|read| read == variable) {
            continue;
        }
        let feed = feeds.get(&input.name);
        if input.ty == PortType::Texture2D {
            match feed {
                Some(feed) => {
                    input_sources.insert(*variable, feed.from);
                }
                None => errors.push(
                    GraphDiagnostic::error(
                        "shader.subgraph_input",
                        format!(
                            "subgraph {} samples texture input '{}'; connect a texture to it",
                            instance.asset, input.name
                        ),
                    )
                    .with_element(GraphElementId::Node(owner)),
                ),
            }
            continue;
        }
        let default = ports
            .input_default(&input.name)
            .or(input.default.as_ref())
            .cloned()
            .unwrap_or_else(|| zero(input.ty));
        let boundary = boundary(node, GraphElementId::Variable(*variable), input, Some(default));
        if let Some(feed) = feed {
            copy.feeds.push(GraphEdge {
                to: boundary.input,
                ..feed.clone()
            });
        }
        input_sources.insert(*variable, boundary.output);
        copy.nodes.push(boundary.node);
    }

    // A boundary at each output the graph reads.
    let mut output_targets = HashMap::new();
    for (port, output) in &outputs {
        let connected = body
            .edges
            .iter()
            .any(|edge| edge.to.node == interface.output_node && edge.to.port == Some(*port));
        if !connected && output.default.is_none() {
            errors.push(
                GraphDiagnostic::error(
                    "shader.subgraph_output",
                    format!(
                        "subgraph {} output '{}' reads nothing and has no default",
                        instance.asset, output.name
                    ),
                )
                .with_element(GraphElementId::Node(owner)),
            );
            continue;
        }
        let boundary = boundary(node, GraphElementId::Port(*port), output, output.default.clone());
        output_targets.insert(*port, boundary.input);
        copy.outputs.insert(output.name.clone(), boundary.output);
        copy.nodes.push(boundary.node);
    }

    for edge in &body.edges {
        let to = if edge.to.node == interface.output_node {
            edge.to.port.and_then(|port| output_targets.get(&port).copied())
        } else if reached.contains(&edge.to.node) && !input_nodes.contains_key(&edge.to.node) {
            Some(copied_endpoint(owner, edge.to))
        } else {
            None
        };
        let from = match input_nodes.get(&edge.from.node) {
            Some(variable) => input_sources.get(variable).copied(),
            None => reached
                .contains(&edge.from.node)
                .then(|| copied_endpoint(owner, edge.from)),
        };
        let (Some(from), Some(to)) = (from, to) else {
            continue;
        };
        copy.edges.push(GraphEdge {
            id: EdgeId::from_u128(derived_id(owner, GraphElementId::Edge(edge.id), COPY)),
            from,
            to,
            ..edge.clone()
        });
    }
    copy
}

/// The body nodes the given outputs of the subgraph depend on.
fn reached_nodes(body: &GraphDocument, output_node: NodeId, outputs: &[&(PortId, InterfacePort)]) -> HashSet<NodeId> {
    let mut pending = body
        .edges
        .iter()
        .filter(|edge| {
            edge.to.node == output_node
                && edge
                    .to
                    .port
                    .is_some_and(|port| outputs.iter().any(|(id, _)| *id == port))
        })
        .map(|edge| edge.from.node)
        .collect::<Vec<_>>();
    let mut reached = HashSet::new();
    while let Some(node) = pending.pop() {
        if node == output_node || !reached.insert(node) {
            continue;
        }
        pending.extend(
            body.edges
                .iter()
                .filter(|edge| edge.to.node == node)
                .map(|edge| edge.from.node),
        );
    }
    reached
}

fn copied_node(owner: NodeId, node: &GraphNode) -> GraphNode {
    let mut copy = node.clone();
    copy.id = copied_node_id(owner, node.id);
    copy.parent = None;
    for port in &mut copy.ports {
        port.id = copied_port_id(owner, port.id);
    }
    copy
}

fn copied_endpoint(owner: NodeId, endpoint: GraphEndpoint) -> GraphEndpoint {
    GraphEndpoint {
        node: copied_node_id(owner, endpoint.node),
        port: endpoint.port.map(|port| copied_port_id(owner, port)),
    }
}

fn copied_node_id(owner: NodeId, node: NodeId) -> NodeId {
    NodeId::from_u128(derived_id(owner, GraphElementId::Node(node), COPY))
}

fn copied_port_id(owner: NodeId, port: PortId) -> PortId {
    PortId::from_u128(derived_id(owner, GraphElementId::Port(port), COPY))
}

struct Boundary {
    node: GraphNode,
    input: GraphEndpoint,
    output: GraphEndpoint,
}

/// The boundary node standing for the interface port `port`, which the
/// body `element` is, in the Subgraph node `owner`.
fn boundary(owner: &GraphNode, element: GraphElementId, port: &InterfacePort, default: Option<GraphValue>) -> Boundary {
    let id = NodeId::from_u128(derived_id(owner.id, element, BOUNDARY_NODE));
    let input = PortId::from_u128(derived_id(owner.id, element, BOUNDARY_INPUT));
    let output = PortId::from_u128(derived_id(owner.id, element, BOUNDARY_OUTPUT));
    let boundary_port = |id, key, direction, capacity, default_value, order| GraphPort {
        id,
        definition: descriptor(key).expect("static boundary port key is valid"),
        direction,
        data_type: port.data_type.clone(),
        capacity,
        default_value,
        order,
        extensions: OpaqueTable::new(),
    };
    Boundary {
        node: GraphNode {
            id,
            kind: descriptor(NODE_BOUNDARY).expect("static boundary node key is valid"),
            kind_version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
            position: owner.position,
            authored_size: None,
            parent: None,
            order: None,
            properties: PropertyMap::new(),
            ports: vec![
                boundary_port(
                    input,
                    PORT_BOUNDARY_INPUT,
                    PortDirection::Input,
                    PortCapacity::Single,
                    default,
                    0,
                ),
                boundary_port(
                    output,
                    PORT_BOUNDARY_OUTPUT,
                    PortDirection::Output,
                    PortCapacity::Multi,
                    None,
                    1,
                ),
            ],
            extensions: OpaqueTable::new(),
        },
        input: GraphEndpoint {
            node: id,
            port: Some(input),
        },
        output: GraphEndpoint {
            node: id,
            port: Some(output),
        },
    }
}

/// What an input of type `ty` reads when neither the Subgraph node nor the
/// subgraph gives it a default.
fn zero(ty: PortType) -> GraphValue {
    match ty {
        PortType::Vec2 => GraphValue::Vec2([0.0; 2]),
        PortType::Vec3 => GraphValue::Vec3([0.0; 3]),
        PortType::Vec4 => GraphValue::Vec4([0.0; 4]),
        PortType::Color => GraphValue::Color([0.0; 4]),
        PortType::Int => GraphValue::I64(0),
        PortType::UInt => GraphValue::U64(0),
        PortType::Bool => GraphValue::Bool(false),
        _ => GraphValue::F64(0.0),
    }
}
