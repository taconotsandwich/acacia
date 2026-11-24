//! A Shader Subgraph imports as its interface, and a Shader Graph using it
//! compiles its body in and imports again when the subgraph changes.

use std::path::Path;

use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::{AssetId, PortCapacity, PortDirection, VariableScope};
use acacia_graph::{
    EdgeId, GraphAssetValue, GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphNode, GraphPort,
    GraphSourceDocument, GraphValue, GraphVariable, NodeId, PortId, VariableId, descriptor,
};
use acacia_material::{
    ShaderSubgraph, ShaderSubgraphPortDefault, ShaderSubgraphPortDescriptor, ShaderSubgraphValueType,
};
use acacia_shader::{
    SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphDescriptorKeys as Keys, shader_graph_domain, shader_graph_node_kinds,
};

use crate::support;

fn port(definition: &str, data_type: &str, direction: PortDirection) -> GraphPort {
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
        order: 0,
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

fn port_id(node: &GraphNode, key: &str) -> PortId {
    node.ports
        .iter()
        .find(|port| port.definition.key.as_str() == key)
        .unwrap()
        .id
}

fn connect(graph: &mut GraphDocument, from: (&GraphNode, &str), to: (&GraphNode, &str)) {
    graph.edges.push(GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_VALUE).unwrap(),
        from: GraphEndpoint {
            node: from.0.id,
            port: Some(port_id(from.0, from.1)),
        },
        to: GraphEndpoint {
            node: to.0.id,
            port: Some(port_id(to.0, to.1)),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    });
}

fn document(id: GraphId) -> GraphDocument {
    GraphDocument::new(id, shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION)
}

fn output_key() -> String {
    format!("{}.Out", Keys::PORT_SUBGRAPH_OUTPUT_PREFIX)
}

/// Subgraph `id`: its Float output "Out" is its Float input "In", which
/// defaults to 0.25, times `factor`.
pub(super) fn scale_subgraph(id: GraphId, factor: f64) -> GraphSourceDocument {
    let input = GraphVariable {
        id: VariableId::new(),
        name: "In".to_owned(),
        data_type: descriptor(Keys::TYPE_FLOAT).unwrap(),
        scope: VariableScope::Input,
        default_value: Some(GraphValue::F64(0.25)),
        order: 0,
        extensions: Default::default(),
    };
    let mut reader = node(
        Keys::NODE_SUBGRAPH_INPUT,
        vec![port(
            Keys::PORT_SUBGRAPH_INPUT_VALUE,
            Keys::TYPE_FLOAT,
            PortDirection::Output,
        )],
    );
    reader.properties.insert(
        descriptor(Keys::PROPERTY_VARIABLE).unwrap().key,
        GraphValue::Variable(input.id),
    );
    let mut multiply = shader_graph_node_kinds()
        .into_iter()
        .find(|kind| kind.reference.key.as_str() == Keys::NODE_MULTIPLY)
        .unwrap()
        .instantiate([0.0, 0.0], None)
        .unwrap();
    multiply
        .ports
        .iter_mut()
        .find(|port| port.definition.key.as_str() == Keys::PORT_ARITHMETIC_B)
        .unwrap()
        .default_value = Some(GraphValue::F64(factor));
    let output = node(
        Keys::NODE_OUTPUT_SUBGRAPH,
        vec![port(&output_key(), Keys::TYPE_FLOAT, PortDirection::Input)],
    );
    let mut graph = document(id);
    connect(
        &mut graph,
        (&reader, Keys::PORT_SUBGRAPH_INPUT_VALUE),
        (&multiply, Keys::PORT_ARITHMETIC_A),
    );
    connect(
        &mut graph,
        (&multiply, Keys::PORT_ARITHMETIC_RESULT),
        (&output, &output_key()),
    );
    graph.variables = vec![input];
    graph.nodes = vec![reader, multiply, output];
    GraphSourceDocument::from_graph(graph).unwrap()
}

/// A Shader Graph whose unlit alpha is the output "Out" of `subgraph`.
pub(super) fn using_subgraph(subgraph: AssetId) -> GraphSourceDocument {
    let mut instance = node(
        Keys::NODE_SUBGRAPH,
        vec![port(&output_key(), Keys::TYPE_FLOAT, PortDirection::Output)],
    );
    instance.properties.insert(
        descriptor(Keys::PROPERTY_SUBGRAPH).unwrap().key,
        GraphValue::Asset(GraphAssetValue {
            asset: subgraph,
            expected: None,
        }),
    );
    let unlit = node(
        Keys::NODE_OUTPUT_UNLIT,
        vec![port(Keys::PORT_UNLIT_ALPHA, Keys::TYPE_FLOAT, PortDirection::Input)],
    );
    let mut graph = document(GraphId::new());
    connect(&mut graph, (&instance, &output_key()), (&unlit, Keys::PORT_UNLIT_ALPHA));
    graph.nodes = vec![instance, unlit];
    GraphSourceDocument::from_graph(graph).unwrap()
}

/// What the import of `asset` published, before its shaders compile.
fn output_bytes(project: &Path, asset: AssetId) -> Vec<u8> {
    ProjectImportStore::open(project)
        .unwrap()
        .read_raw_output(&ImportTarget::default(), asset)
        .unwrap()
        .expect("the import published the asset")
}

#[test]
fn a_subgraph_imports_as_its_interface_and_its_edits_import_the_graphs_using_it_again() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    std::fs::create_dir_all(&asset_dir).unwrap();
    let subgraph_path = asset_dir.join("scale.acaciadata");
    let graph_path = asset_dir.join("lit.acaciadata");
    let subgraph_id = GraphId::new();
    std::fs::write(&subgraph_path, scale_subgraph(subgraph_id, 3.0).source_bytes()).unwrap();
    let service = support::import_service(
        project.path(),
        ImportTarget::default(),
        &["acacia-graph", "acacia-rendering", "acacia-rendering3d"],
    );

    let subgraph = service.import_file(&subgraph_path).unwrap().asset_id;
    let transaction = service.begin().unwrap();
    assert_eq!(
        transaction.registry().lookup(subgraph).unwrap().type_name(),
        "acacia.material.shadersubgraph"
    );
    assert!(
        transaction
            .registry()
            .lookup_by_path("assets/scale.acaciadata#graph/material.acaciadata")
            .is_none(),
        "a subgraph publishes no material"
    );
    drop(transaction);
    let interface = output_bytes(project.path(), subgraph);
    let interface: ShaderSubgraph =
        acacia_binary::from_value(acacia_binary::binary_value::decode(&interface).unwrap()).unwrap();
    assert_eq!(
        interface,
        ShaderSubgraph {
            inputs: vec![ShaderSubgraphPortDescriptor {
                name: "In".to_owned(),
                value_type: ShaderSubgraphValueType::Float,
                default: Some(ShaderSubgraphPortDefault::Float { value: 0.25 }),
            }],
            outputs: vec![ShaderSubgraphPortDescriptor {
                name: "Out".to_owned(),
                value_type: ShaderSubgraphValueType::Float,
                default: None,
            }],
        }
    );

    std::fs::write(&graph_path, using_subgraph(subgraph).source_bytes()).unwrap();
    let shader = service.import_file(&graph_path).unwrap().asset_id;
    let first = String::from_utf8(output_bytes(project.path(), shader)).unwrap();
    assert!(first.contains("3.0"), "{first}");
    assert!(!first.contains("7.0"), "{first}");
    let record = service
        .begin()
        .unwrap()
        .manifest()
        .record_for_output(shader)
        .unwrap()
        .clone();
    for output in &record.outputs {
        assert_eq!(output.dependencies, [subgraph]);
    }

    std::fs::write(&subgraph_path, scale_subgraph(subgraph_id, 7.0).source_bytes()).unwrap();
    assert!(service.import_file(&subgraph_path).unwrap().executed);
    let stale = service.stale_assets().unwrap();
    assert!(stale.is_empty(), "{stale:?}");
    let second = String::from_utf8(output_bytes(project.path(), shader)).unwrap();
    assert!(second.contains("7.0"), "{second}");
    assert!(!second.contains("3.0"), "{second}");
}
