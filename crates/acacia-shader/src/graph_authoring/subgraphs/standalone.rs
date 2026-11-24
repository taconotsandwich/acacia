//! A Shader Subgraph as a material graph of its own, so compiling it shows
//! its body's errors on the subgraph rather than first on a graph using it.
//! Its inputs read their defaults, and its connected outputs all feed an
//! unlit output, so everything they depend on compiles.

use acacia_core::PortCapacity;
use acacia_core::PortDirection;
use acacia_core::VariableScope;
use acacia_graph::{
    EdgeId, GraphDocument, GraphEdge, GraphElementId, GraphEndpoint, GraphNode, GraphPort, GraphValue, NodeId,
    OpaqueTable, PortId, PropertyMap, descriptor,
};

use super::origins::{Origins, derived_id};
use super::{Interface, is_vertex_uv0};
use crate::graph_authoring::ShaderGraphDescriptorKeys as Keys;
use crate::graph_authoring::lowering::nodes::property;
use crate::graph_authoring::lowering::ports::port_type;
use crate::graph_compiler::PortType;

const OUTPUT_NODE: u8 = 0;
const OUTPUT_PORT: u8 = 1;
const RESULT_PORT: u8 = 2;
const RESULT_EDGE: u8 = 3;

/// `graph`, whose interface is `interface`, as a material graph, and the
/// node each element it made up stands for.
pub(in crate::graph_authoring) fn standalone_graph(
    graph: &GraphDocument,
    interface: &Interface,
) -> (GraphDocument, Origins) {
    let mut standalone = graph.clone();
    for variable in &mut standalone.variables {
        if variable.scope == VariableScope::Input
            && let Some(input) = interface.input_of(variable.id)
            && input
                .default
                .as_ref()
                .is_some_and(|value| is_vertex_uv0(value, input.ty))
        {
            variable.default_value = None;
        }
    }
    for node in &mut standalone.nodes {
        if node.kind.key.as_str() == Keys::NODE_SUBGRAPH_INPUT {
            read_input_as_parameter(node, interface);
        }
    }

    let mut origins = Origins::default();
    let Some(output) = standalone
        .nodes
        .iter_mut()
        .find(|node| node.id == interface.output_node)
    else {
        return (standalone, origins);
    };
    let connected = graph
        .edges
        .iter()
        .filter(|edge| edge.to.node == interface.output_node)
        .filter_map(|edge| edge.to.port)
        .collect::<Vec<_>>();
    let (result, unlit, edge) = combine_outputs(output, &connected);
    for element in [
        GraphElementId::Port(result),
        GraphElementId::Node(unlit.id),
        GraphElementId::Edge(edge.id),
    ]
    .into_iter()
    .chain(unlit.ports.iter().map(|port| GraphElementId::Port(port.id)))
    {
        origins.insert(element, interface.output_node, "");
    }
    standalone.nodes.push(unlit);
    standalone.edges.push(edge);
    (standalone, origins)
}

/// Makes the Subgraph Input node `node` read its input's default: the mesh's
/// first UV set, or a material property with the input's default.
fn read_input_as_parameter(node: &mut GraphNode, interface: &Interface) {
    let input = match property(node, Keys::PROPERTY_VARIABLE) {
        Some(GraphValue::Variable(variable)) => interface.input_of(*variable),
        _ => None,
    };
    let reads_uv0 = input.is_some_and(|input| {
        input
            .default
            .as_ref()
            .is_some_and(|value| is_vertex_uv0(value, input.ty))
    });
    let (kind, port) = if reads_uv0 {
        node.properties.clear();
        (Keys::NODE_VERTEX_UV, Keys::PORT_VERTEX_UV_VALUE)
    } else {
        (Keys::NODE_PARAMETER, Keys::PORT_PARAMETER_VALUE)
    };
    node.kind = descriptor(kind).expect("static Shader Graph node key is valid");
    for output in &mut node.ports {
        output.definition = descriptor(port).expect("static Shader Graph port key is valid");
    }
}

/// Turns the Subgraph Output node `output` into a custom function of its
/// `connected` ports, and returns that function's result port, an unlit
/// output, and the edge between them.
fn combine_outputs(output: &mut GraphNode, connected: &[PortId]) -> (PortId, GraphNode, GraphEdge) {
    let owner = output.id;
    output.kind = descriptor(Keys::NODE_CUSTOM_FUNCTION).expect("static Shader Graph node key is valid");
    output.properties = PropertyMap::from([(
        descriptor(Keys::PROPERTY_FUNCTION_BODY)
            .expect("static Shader Graph property key is valid")
            .key,
        GraphValue::String("return vec4<f32>(0.0, 0.0, 0.0, 1.0);".to_owned()),
    )]);
    output.ports.retain(|port| connected.contains(&port.id));
    output.ports.sort_by_key(|port| (port.order, port.id));
    for (index, port) in output.ports.iter_mut().enumerate() {
        port.definition = descriptor(&format!("{}.o{index}", Keys::PORT_CUSTOM_INPUT_PREFIX))
            .expect("generated custom input key is valid");
        port.order = index as i32;
        port.default_value = None;
        if !matches!(
            port_type(&port.data_type),
            Some(PortType::Float | PortType::Vec2 | PortType::Vec3 | PortType::Vec4 | PortType::Color)
        ) {
            port.data_type = descriptor(Keys::TYPE_FLOAT).expect("static Shader Graph type key is valid");
        }
    }
    let element = GraphElementId::Node(owner);
    let result = PortId::from_u128(derived_id(owner, element, RESULT_PORT));
    output.ports.push(port(
        result,
        Keys::PORT_OUTPUT,
        PortDirection::Output,
        PortCapacity::Multi,
        output.ports.len() as i32,
    ));

    let unlit_id = NodeId::from_u128(derived_id(owner, element, OUTPUT_NODE));
    let color = PortId::from_u128(derived_id(owner, element, OUTPUT_PORT));
    let unlit = GraphNode {
        id: unlit_id,
        kind: descriptor(Keys::NODE_OUTPUT_UNLIT).expect("static Shader Graph node key is valid"),
        kind_version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
        position: output.position,
        authored_size: None,
        parent: None,
        order: None,
        properties: PropertyMap::new(),
        ports: vec![port(
            color,
            Keys::PORT_UNLIT_COLOR,
            PortDirection::Input,
            PortCapacity::Single,
            0,
        )],
        extensions: OpaqueTable::new(),
    };
    let edge = GraphEdge {
        id: EdgeId::from_u128(derived_id(owner, element, RESULT_EDGE)),
        kind: descriptor(Keys::EDGE_VALUE).expect("static Shader Graph edge key is valid"),
        from: GraphEndpoint {
            node: owner,
            port: Some(result),
        },
        to: GraphEndpoint {
            node: unlit_id,
            port: Some(color),
        },
        order: None,
        properties: PropertyMap::new(),
        extensions: OpaqueTable::new(),
    };
    (result, unlit, edge)
}

fn port(id: PortId, key: &str, direction: PortDirection, capacity: PortCapacity, order: i32) -> GraphPort {
    GraphPort {
        id,
        definition: descriptor(key).expect("static Shader Graph port key is valid"),
        direction,
        data_type: descriptor(Keys::TYPE_COLOR).expect("static Shader Graph type key is valid"),
        capacity,
        default_value: None,
        order,
        extensions: OpaqueTable::new(),
    }
}
