use std::collections::HashMap;

use acacia_core::AssetId;
use acacia_core::PortCapacity;
use acacia_core::PortDirection;
use acacia_core::VariableScope;
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphAssetValue, GraphCompileContext,
    GraphCompileError, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphEdge, GraphElementId, GraphEndpoint,
    GraphId, GraphNode, GraphPort, GraphTargetProfile, GraphValue, GraphVariable, NodeId, PortId, VariableId,
    descriptor,
};

use super::ShaderSubgraphInterface;
use crate::graph_authoring::{
    CompiledShaderGraph, SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphDescriptorKeys as Keys, compile_shader_graph,
    compile_shader_subgraph, shader_graph_domain, shader_graph_node_kinds,
};

mod inline;
mod interface;

/// Graph sources by asset, as an importer serves them to a compile.
#[derive(Default)]
struct Library(HashMap<AssetId, GraphDocument>);

impl Library {
    fn with(mut self, asset: AssetId, graph: GraphDocument) -> Self {
        self.0.insert(asset, graph);
        self
    }
}

impl GraphAssetResolver for Library {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Ok(asset)
    }

    fn graph(&mut self, asset: AssetId) -> Result<GraphDocument, GraphAssetResolveError> {
        self.0
            .get(&asset)
            .cloned()
            .ok_or_else(|| GraphAssetResolveError::Unresolved {
                asset,
                message: "no such graph".to_owned(),
            })
    }
}

struct Compiled<T> {
    output: T,
    diagnostics: GraphDiagnostics,
    dependencies: Vec<AssetId>,
}

/// `graph`, compiled into a fresh asset as a material's graph.
fn compile(graph: &GraphDocument, library: &mut Library) -> Result<Compiled<CompiledShaderGraph>, GraphCompileError> {
    let target = GraphTargetProfile::default();
    let mut context = GraphCompileContext::new(&target, library).with_source_asset(AssetId::new());
    let output = compile_shader_graph(graph, &mut context)?;
    let (dependencies, diagnostics) = context.finish();
    Ok(Compiled {
        output,
        diagnostics,
        dependencies,
    })
}

/// `graph`, compiled as the Shader Subgraph `asset`.
fn compile_subgraph(
    graph: &GraphDocument,
    asset: AssetId,
    library: &mut Library,
) -> Result<Compiled<ShaderSubgraphInterface>, GraphCompileError> {
    let target = GraphTargetProfile::default();
    let mut context = GraphCompileContext::new(&target, library).with_source_asset(asset);
    let output = compile_shader_subgraph(graph, &mut context)?;
    let (dependencies, diagnostics) = context.finish();
    Ok(Compiled {
        output,
        diagnostics,
        dependencies,
    })
}

/// The one error `failure` carries.
fn only_error(failure: GraphCompileError) -> GraphDiagnostic {
    let errors = failure.diagnostics.into_vec();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    errors.into_iter().next().unwrap()
}

fn document() -> GraphDocument {
    GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION)
}

fn palette(key: &str) -> GraphNode {
    shader_graph_node_kinds()
        .into_iter()
        .find(|kind| kind.reference.key.as_str() == key)
        .unwrap()
        .instantiate([0.0, 0.0], None)
        .unwrap()
}

fn constant(value: f64) -> GraphNode {
    let mut constant = palette(Keys::NODE_CONSTANT_FLOAT);
    constant
        .properties
        .insert(descriptor(Keys::PROPERTY_VALUE).unwrap().key, GraphValue::F64(value));
    constant
}

fn port_id(node: &GraphNode, key: &str) -> PortId {
    node.ports
        .iter()
        .find(|port| port.definition.key.as_str() == key)
        .unwrap_or_else(|| panic!("node {} has port {key}", node.kind.key))
        .id
}

fn port_mut<'n>(node: &'n mut GraphNode, key: &str) -> &'n mut GraphPort {
    node.ports
        .iter_mut()
        .find(|port| port.definition.key.as_str() == key)
        .unwrap()
}

fn connect(graph: &mut GraphDocument, from: &GraphNode, output: &str, to: &GraphNode, input: &str) {
    graph.edges.push(GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_VALUE).unwrap(),
        from: GraphEndpoint {
            node: from.id,
            port: Some(port_id(from, output)),
        },
        to: GraphEndpoint {
            node: to.id,
            port: Some(port_id(to, input)),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    });
}

fn variable(name: &str, data_type: &str, default_value: Option<GraphValue>, order: i32) -> GraphVariable {
    GraphVariable {
        id: VariableId::new(),
        name: name.to_owned(),
        data_type: descriptor(data_type).unwrap(),
        scope: VariableScope::Input,
        default_value,
        order,
        extensions: Default::default(),
    }
}

fn port(definition: &str, data_type: &str, direction: PortDirection, order: i32) -> GraphPort {
    GraphPort {
        id: PortId::new(),
        definition: descriptor(definition).unwrap(),
        direction,
        data_type: descriptor(data_type).unwrap(),
        capacity: match direction {
            PortDirection::Input => PortCapacity::Single,
            PortDirection::Output => PortCapacity::Multi,
        },
        default_value: None,
        order,
        extensions: Default::default(),
    }
}

fn node(kind: &str, ports: Vec<GraphPort>) -> GraphNode {
    GraphNode {
        id: NodeId::new(),
        kind: descriptor(kind).unwrap(),
        kind_version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
        position: [0.0, 0.0],
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports,
        extensions: Default::default(),
    }
}

fn input_key(name: &str) -> String {
    format!("{}.{name}", Keys::PORT_SUBGRAPH_INPUT_PREFIX)
}

fn output_key(name: &str) -> String {
    format!("{}.{name}", Keys::PORT_SUBGRAPH_OUTPUT_PREFIX)
}

/// A node reading `variable`: a Subgraph Input in a subgraph, a Parameter
/// in a material's graph.
fn reader(kind: &str, value_port: &str, variable: &GraphVariable) -> GraphNode {
    let mut reader = node(
        kind,
        vec![port(
            value_port,
            variable.data_type.key.as_str(),
            PortDirection::Output,
            0,
        )],
    );
    reader.properties.insert(
        descriptor(Keys::PROPERTY_VARIABLE).unwrap().key,
        GraphValue::Variable(variable.id),
    );
    reader
}

fn subgraph_input(variable: &GraphVariable) -> GraphNode {
    reader(Keys::NODE_SUBGRAPH_INPUT, Keys::PORT_SUBGRAPH_INPUT_VALUE, variable)
}

fn parameter(variable: &GraphVariable) -> GraphNode {
    reader(Keys::NODE_PARAMETER, Keys::PORT_PARAMETER_VALUE, variable)
}

/// A Subgraph Output with the given (name, type) outputs, in order.
fn subgraph_output(outputs: &[(&str, &str)]) -> GraphNode {
    node(
        Keys::NODE_OUTPUT_SUBGRAPH,
        (0..)
            .zip(outputs)
            .map(|(order, (name, ty))| port(&output_key(name), ty, PortDirection::Input, order))
            .collect(),
    )
}

/// A Subgraph node using `asset`, with the given (name, type) ports.
fn subgraph_node(asset: AssetId, inputs: &[(&str, &str)], outputs: &[(&str, &str)]) -> GraphNode {
    let ports = (0..)
        .zip(inputs)
        .map(|(order, (name, ty))| port(&input_key(name), ty, PortDirection::Input, order))
        .chain(
            (100..)
                .zip(outputs)
                .map(|(order, (name, ty))| port(&output_key(name), ty, PortDirection::Output, order)),
        )
        .collect();
    let mut subgraph = node(Keys::NODE_SUBGRAPH, ports);
    subgraph.properties.insert(
        descriptor(Keys::PROPERTY_SUBGRAPH).unwrap().key,
        GraphValue::Asset(GraphAssetValue { asset, expected: None }),
    );
    subgraph
}

/// A subgraph whose Float output "Out" is its Float input "In", which
/// defaults to 0.25, times three.
fn scale_subgraph() -> GraphDocument {
    let mut graph = document();
    let input = variable("In", Keys::TYPE_FLOAT, Some(GraphValue::F64(0.25)), 0);
    let reader = subgraph_input(&input);
    let mut multiply = palette(Keys::NODE_MULTIPLY);
    port_mut(&mut multiply, Keys::PORT_ARITHMETIC_B).default_value = Some(GraphValue::F64(3.0));
    let output = subgraph_output(&[("Out", Keys::TYPE_FLOAT)]);
    connect(
        &mut graph,
        &reader,
        Keys::PORT_SUBGRAPH_INPUT_VALUE,
        &multiply,
        Keys::PORT_ARITHMETIC_A,
    );
    connect(
        &mut graph,
        &multiply,
        Keys::PORT_ARITHMETIC_RESULT,
        &output,
        &output_key("Out"),
    );
    graph.variables.push(input);
    graph.nodes = vec![reader, multiply, output];
    graph
}

/// A material graph whose unlit alpha reads output `output` of `subgraph`.
fn alpha_from(subgraph: &GraphNode, output: &str) -> GraphDocument {
    let mut graph = document();
    let unlit = palette(Keys::NODE_OUTPUT_UNLIT);
    connect(
        &mut graph,
        subgraph,
        &output_key(output),
        &unlit,
        Keys::PORT_UNLIT_ALPHA,
    );
    graph.nodes = vec![subgraph.clone(), unlit];
    graph
}

/// Whether `element` is one the author made in `graph`.
fn authored(graph: &GraphDocument, element: &GraphElementId) -> bool {
    match element {
        GraphElementId::Node(id) => graph.node(*id).is_some(),
        GraphElementId::Port(id) => graph.port(*id).is_some(),
        GraphElementId::Edge(id) => graph.edges.iter().any(|edge| edge.id == *id),
        GraphElementId::Variable(id) => graph.variables.iter().any(|variable| variable.id == *id),
        GraphElementId::Group(_) | GraphElementId::Note(_) => false,
    }
}
