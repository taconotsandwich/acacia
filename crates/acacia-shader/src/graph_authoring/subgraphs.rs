//! Shader Subgraphs: graphs with a Subgraph Output instead of a surface
//! output, which other Shader Graphs use through Subgraph nodes. A subgraph's
//! interface is its Input variables and its Subgraph Output's ports; a graph
//! using it gets a copy of its body in place of the Subgraph node.

mod flatten;
mod inline;
mod origins;
mod standalone;

use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_core::PortDirection;
use acacia_core::VariableScope;
use acacia_graph::{
    DescriptorRef, GraphCompileError, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphElementId, GraphNode,
    GraphValue, NodeId, PortId, VariableId, descriptor,
};

use crate::ShaderGraphValue;
use crate::graph_compiler::{PortType, PropertyDefault};

use super::ShaderGraphDescriptorKeys as Keys;
use super::lowering::defaults::checked_default;
use super::lowering::nodes::property;
use super::lowering::ports::port_type;

pub(super) use flatten::{flatten, load_subgraphs};
pub(super) use origins::Origins;
pub(super) use standalone::standalone_graph;

/// The value an interface port carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderSubgraphValueType {
    Float,
    Vec2,
    Vec3,
    Vec4,
    Color,
    Int,
    UInt,
    Bool,
    Texture2D,
}

/// What an interface port reads when nothing connects to it.
#[derive(Clone, Debug, PartialEq)]
pub enum ShaderSubgraphPortDefault {
    Value(ShaderGraphValue),
    /// The mesh's first UV set.
    VertexUV0,
    Texture2D(AssetId),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShaderSubgraphPort {
    pub name: String,
    pub value_type: ShaderSubgraphValueType,
    pub default: Option<ShaderSubgraphPortDefault>,
}

/// The ports a Subgraph node using a subgraph shows, in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShaderSubgraphInterface {
    pub inputs: Vec<ShaderSubgraphPort>,
    pub outputs: Vec<ShaderSubgraphPort>,
}

/// Whether `graph` is a Shader Subgraph rather than a material's graph.
pub fn shader_graph_is_subgraph(graph: &GraphDocument) -> bool {
    graph
        .nodes
        .iter()
        .any(|node| node.kind.key.as_str() == Keys::NODE_OUTPUT_SUBGRAPH)
}

/// Reads the public interface of `graph` if it is a valid Shader Subgraph.
pub fn shader_subgraph_interface(graph: &GraphDocument) -> Option<ShaderSubgraphInterface> {
    if !shader_graph_is_subgraph(graph) {
        return None;
    }
    read_interface(graph).ok().map(|interface| interface.public())
}

/// One input or output of a subgraph's interface, with its default checked.
pub(super) struct InterfacePort {
    pub(super) name: String,
    pub(super) ty: PortType,
    pub(super) data_type: DescriptorRef,
    pub(super) default: Option<GraphValue>,
}

/// A subgraph's interface: its inputs by the Input variable each one is,
/// and its outputs by the Subgraph Output port each one is.
pub(super) struct Interface {
    pub(super) output_node: NodeId,
    pub(super) inputs: Vec<(VariableId, InterfacePort)>,
    pub(super) outputs: Vec<(PortId, InterfacePort)>,
}

impl Interface {
    pub(super) fn input(&self, name: &str) -> Option<&InterfacePort> {
        self.inputs
            .iter()
            .map(|(_, input)| input)
            .find(|input| input.name == name)
    }

    pub(super) fn output(&self, name: &str) -> Option<&InterfacePort> {
        self.outputs
            .iter()
            .map(|(_, output)| output)
            .find(|output| output.name == name)
    }

    pub(super) fn input_of(&self, variable: VariableId) -> Option<&InterfacePort> {
        self.inputs
            .iter()
            .find_map(|(id, input)| (*id == variable).then_some(input))
    }

    pub(super) fn public(&self) -> ShaderSubgraphInterface {
        let port = |port: &InterfacePort| ShaderSubgraphPort {
            name: port.name.clone(),
            value_type: public_type(port.ty),
            default: port.default.as_ref().and_then(|value| public_default(value, port.ty)),
        };
        ShaderSubgraphInterface {
            inputs: self.inputs.iter().map(|(_, input)| port(input)).collect(),
            outputs: self.outputs.iter().map(|(_, output)| port(output)).collect(),
        }
    }
}

/// Reads and checks the interface of the Shader Subgraph `graph`, and that
/// it holds nothing a subgraph cannot: surface outputs and material
/// properties.
pub(super) fn read_interface(graph: &GraphDocument) -> Result<Interface, GraphDiagnostics> {
    let mut diagnostics = GraphDiagnostics::new();
    let mut output_nodes = Vec::new();
    for node in &graph.nodes {
        match node.kind.key.as_str() {
            Keys::NODE_OUTPUT_SUBGRAPH => output_nodes.push(node),
            Keys::NODE_OUTPUT_UNLIT | Keys::NODE_OUTPUT_PBR => diagnostics.push(node_error(
                node,
                "shader.subgraph_master",
                "a Shader Subgraph ends in its Subgraph Output, not a surface output",
            )),
            Keys::NODE_PARAMETER => diagnostics.push(node_error(
                node,
                "shader.subgraph_property",
                "a Shader Subgraph declares no material properties; read an input with a \
                 Subgraph Input node",
            )),
            _ => {}
        }
    }
    let output_node = match output_nodes.as_slice() {
        [node] => Some(*node),
        [] => {
            diagnostics.push(GraphDiagnostic::error(
                "shader.subgraph_output",
                "a Shader Subgraph needs a Subgraph Output node",
            ));
            None
        }
        many => {
            for node in many {
                diagnostics.push(node_error(
                    node,
                    "shader.subgraph_output",
                    "a Shader Subgraph has exactly one Subgraph Output node",
                ));
            }
            None
        }
    };
    let inputs = read_inputs(graph, &mut diagnostics);
    let outputs = output_node
        .map(|node| read_outputs(node, &mut diagnostics))
        .unwrap_or_default();
    check_input_nodes(graph, &inputs, &mut diagnostics);
    match output_node {
        Some(node) if !diagnostics.has_errors() => Ok(Interface {
            output_node: node.id,
            inputs,
            outputs,
        }),
        _ => Err(diagnostics),
    }
}

/// Refuses what only a Shader Subgraph may hold, in the material graph
/// `graph`.
pub(super) fn check_material_graph(graph: &GraphDocument) -> Result<(), GraphCompileError> {
    if shader_graph_is_subgraph(graph) {
        return Err(super::failure(
            "graph is a Shader Subgraph",
            [GraphDiagnostic::error(
                "shader.subgraph_document",
                "a Shader Subgraph publishes its interface rather than a material",
            )],
        ));
    }
    let mut diagnostics = GraphDiagnostics::new();
    for node in &graph.nodes {
        if node.kind.key.as_str() == Keys::NODE_SUBGRAPH_INPUT {
            diagnostics.push(node_error(
                node,
                "shader.subgraph_input_node",
                "Subgraph Input nodes read a Shader Subgraph's inputs; a material graph reads \
                 material properties with Parameter nodes",
            ));
        }
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(GraphCompileError {
            message: "Shader Graph holds Shader Subgraph nodes".to_owned(),
            diagnostics,
        })
    }
}

fn read_inputs(graph: &GraphDocument, diagnostics: &mut GraphDiagnostics) -> Vec<(VariableId, InterfacePort)> {
    let mut variables = graph
        .variables
        .iter()
        .filter(|variable| variable.scope == VariableScope::Input)
        .collect::<Vec<_>>();
    variables.sort_by_key(|variable| (variable.order, variable.id));
    let mut names = HashSet::new();
    let mut inputs = Vec::new();
    for variable in variables {
        let error = |message: String| {
            GraphDiagnostic::error("shader.subgraph_input", message).with_element(GraphElementId::Variable(variable.id))
        };
        let Some(ty) = port_type(&variable.data_type) else {
            diagnostics.push(error(format!(
                "subgraph input '{}' has unsupported type '{}'",
                variable.name, variable.data_type.key
            )));
            continue;
        };
        if !port_name_is_valid(Keys::PORT_SUBGRAPH_INPUT_PREFIX, &variable.name) {
            diagnostics.push(error(format!(
                "subgraph input name '{}' cannot name a port",
                variable.name
            )));
            continue;
        }
        if !names.insert(variable.name.as_str()) {
            diagnostics.push(error(format!(
                "subgraph input name '{}' is already used",
                variable.name
            )));
            continue;
        }
        if let Some(value) = &variable.default_value
            && let Err(reason) = check_default(value, ty)
        {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.subgraph_default",
                    format!("default for subgraph input '{}' {reason}", variable.name),
                )
                .with_element(GraphElementId::Variable(variable.id)),
            );
            continue;
        }
        inputs.push((
            variable.id,
            InterfacePort {
                name: variable.name.clone(),
                ty,
                data_type: variable.data_type.clone(),
                default: variable.default_value.clone(),
            },
        ));
    }
    inputs
}

fn read_outputs(node: &GraphNode, diagnostics: &mut GraphDiagnostics) -> Vec<(PortId, InterfacePort)> {
    let mut ports = node.ports.iter().collect::<Vec<_>>();
    ports.sort_by_key(|port| (port.order, port.id));
    let mut names = HashSet::new();
    let mut outputs = Vec::new();
    for port in ports {
        let error = |code: &str, message: String| {
            GraphDiagnostic::error(code, message).with_element(GraphElementId::Port(port.id))
        };
        let name = port_name(port.definition.key.as_str(), Keys::PORT_SUBGRAPH_OUTPUT_PREFIX);
        let Some(name) = name.filter(|_| port.direction == PortDirection::Input) else {
            diagnostics.push(error(
                "shader.subgraph_output",
                format!("port '{}' is not a subgraph output", port.definition.key),
            ));
            continue;
        };
        let Some(ty) = port_type(&port.data_type).filter(|ty| *ty != PortType::Texture2D) else {
            diagnostics.push(error(
                "shader.subgraph_output",
                format!(
                    "subgraph output '{name}' has type '{}'; outputs carry values",
                    port.data_type.key
                ),
            ));
            continue;
        };
        if !names.insert(name) {
            diagnostics.push(error(
                "shader.subgraph_output",
                format!("subgraph output name '{name}' is already used"),
            ));
            continue;
        }
        if let Some(value) = &port.default_value
            && let Err(reason) = check_default(value, ty)
        {
            diagnostics.push(error(
                "shader.subgraph_default",
                format!("default for subgraph output '{name}' {reason}"),
            ));
            continue;
        }
        outputs.push((
            port.id,
            InterfacePort {
                name: name.to_owned(),
                ty,
                data_type: port.data_type.clone(),
                default: port.default_value.clone(),
            },
        ));
    }
    outputs
}

/// Each Subgraph Input node reads one interface input, through one port of
/// that input's type.
fn check_input_nodes(
    graph: &GraphDocument,
    inputs: &[(VariableId, InterfacePort)],
    diagnostics: &mut GraphDiagnostics,
) {
    for node in &graph.nodes {
        if node.kind.key.as_str() != Keys::NODE_SUBGRAPH_INPUT {
            continue;
        }
        let input = match property(node, Keys::PROPERTY_VARIABLE) {
            Some(GraphValue::Variable(variable)) => {
                inputs.iter().find_map(|(id, input)| (id == variable).then_some(input))
            }
            _ => None,
        };
        let Some(input) = input else {
            let mut diagnostic = node_error(
                node,
                "shader.subgraph_input_node",
                "a Subgraph Input node reads one of the subgraph's inputs",
            );
            diagnostic.property = descriptor(Keys::PROPERTY_VARIABLE).ok();
            diagnostics.push(diagnostic);
            continue;
        };
        let reads_input = matches!(
            node.ports.as_slice(),
            [port] if port.direction == PortDirection::Output
                && port.definition.key.as_str() == Keys::PORT_OUTPUT
                && port.data_type.key == input.data_type.key
        );
        if !reads_input {
            diagnostics.push(node_error(
                node,
                "shader.subgraph_input_node",
                &format!(
                    "a Subgraph Input node reading '{}' has one output port of its type",
                    input.name
                ),
            ));
        }
    }
}

/// The interface name a port definition `key` carries after `prefix`.
pub(super) fn port_name<'k>(key: &'k str, prefix: &str) -> Option<&'k str> {
    key.strip_prefix(prefix)?
        .strip_prefix('.')
        .filter(|name| !name.is_empty())
}

fn port_name_is_valid(prefix: &str, name: &str) -> bool {
    !name.is_empty() && descriptor(&format!("{prefix}.{name}")).is_ok()
}

fn check_default(value: &GraphValue, ty: PortType) -> Result<(), String> {
    match (ty, value) {
        (PortType::Texture2D, GraphValue::Asset(_)) => Ok(()),
        (PortType::Texture2D, _) => Err("must be a texture asset".to_owned()),
        _ if is_vertex_uv0(value, ty) => Ok(()),
        _ => checked_default(value, ty).map(|_| ()),
    }
}

/// Whether `value` defaults a `ty` port to the mesh's first UV set.
pub(super) fn is_vertex_uv0(value: &GraphValue, ty: PortType) -> bool {
    ty == PortType::Vec2 && matches!(value, GraphValue::Enum(key) if key.as_str() == Keys::DEFAULT_UV0)
}

fn public_default(value: &GraphValue, ty: PortType) -> Option<ShaderSubgraphPortDefault> {
    if let GraphValue::Asset(asset) = value {
        return (ty == PortType::Texture2D && asset.asset != AssetId::NIL)
            .then_some(ShaderSubgraphPortDefault::Texture2D(asset.asset));
    }
    if is_vertex_uv0(value, ty) {
        return Some(ShaderSubgraphPortDefault::VertexUV0);
    }
    let value = match checked_default(value, ty).ok()? {
        PropertyDefault::Float(value) => ShaderGraphValue::Float(value),
        PropertyDefault::Vec2(value) => ShaderGraphValue::Vec2(value),
        PropertyDefault::Vec3(value) => ShaderGraphValue::Vec3(value),
        PropertyDefault::Vec4(value) => ShaderGraphValue::Vec4(value),
        PropertyDefault::Color(value) => ShaderGraphValue::Color(value),
        PropertyDefault::Int(value) => ShaderGraphValue::Int(value),
        PropertyDefault::UInt(value) => ShaderGraphValue::UInt(value),
        PropertyDefault::Bool(value) => ShaderGraphValue::Bool(value),
        PropertyDefault::Texture2D(_) => return None,
    };
    Some(ShaderSubgraphPortDefault::Value(value))
}

fn public_type(ty: PortType) -> ShaderSubgraphValueType {
    match ty {
        PortType::Float => ShaderSubgraphValueType::Float,
        PortType::Vec2 => ShaderSubgraphValueType::Vec2,
        PortType::Vec3 => ShaderSubgraphValueType::Vec3,
        PortType::Vec4 => ShaderSubgraphValueType::Vec4,
        PortType::Color => ShaderSubgraphValueType::Color,
        PortType::Int => ShaderSubgraphValueType::Int,
        PortType::UInt => ShaderSubgraphValueType::UInt,
        PortType::Bool => ShaderSubgraphValueType::Bool,
        PortType::Texture2D => ShaderSubgraphValueType::Texture2D,
        _ => unreachable!("interface ports carry Shader Graph types"),
    }
}

fn node_error(node: &GraphNode, code: &str, message: &str) -> GraphDiagnostic {
    GraphDiagnostic::error(code, message).with_element(GraphElementId::Node(node.id))
}

#[cfg(test)]
#[path = "../tests/graph_authoring/subgraphs/mod.rs"]
mod tests;
