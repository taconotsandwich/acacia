use super::*;

use acacia_core::AssetId;
use acacia_core::PortCapacity;
use acacia_core::PortDirection;
use acacia_graph::{
    EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphEdge, GraphEndpoint, GraphId, GraphNode, GraphPort,
    GraphTargetProfile, GraphValue, NodeId, PortId, descriptor,
};
use acacia_shader::{SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphDescriptorKeys as Keys, ShaderGraphReflection};

struct AnyAsset;

impl GraphAssetResolver for AnyAsset {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Ok(asset)
    }
}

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

fn node(kind: &str, port: GraphPort) -> GraphNode {
    GraphNode {
        id: NodeId::new(),
        kind: descriptor(kind).unwrap(),
        kind_version: 0,
        position: [0.0, 0.0],
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports: vec![port],
        extensions: Default::default(),
    }
}

/// A constant color feeding an unlit output.
fn unlit_graph() -> GraphDocument {
    let color_out = port(Keys::PORT_CONSTANT_COLOR_VALUE, Keys::TYPE_COLOR, PortDirection::Output);
    let mut color = node(Keys::NODE_CONSTANT_COLOR, color_out.clone());
    color.properties.insert(
        descriptor(Keys::PROPERTY_VALUE).unwrap().key,
        GraphValue::Color([0.2, 0.4, 0.8, 1.0]),
    );
    let output_color = port(Keys::PORT_UNLIT_COLOR, Keys::TYPE_COLOR, PortDirection::Input);
    let output = node(Keys::NODE_OUTPUT_UNLIT, output_color.clone());
    let edge = GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_VALUE).unwrap(),
        from: GraphEndpoint {
            node: color.id,
            port: Some(color_out.id),
        },
        to: GraphEndpoint {
            node: output.id,
            port: Some(output_color.id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    };
    let mut graph = GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION);
    graph.nodes = vec![color, output];
    graph.edges = vec![edge];
    graph
}

#[test]
fn a_compiled_shader_graph_publishes_its_wgsl_and_reflection() {
    let graph = unlit_graph();
    let target = GraphTargetProfile::default();
    let mut resolver = AnyAsset;
    let compiled = {
        let mut context = GraphCompileContext::new(&target, &mut resolver);
        compile_shader_graph(&graph, &mut context).unwrap()
    };
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    let output = ShaderGraphCompiler::new().compile(&graph, &mut context).unwrap();

    assert_eq!(output.type_name, "acacia.shader.shader");
    assert_eq!(output.bytes, compiled.wgsl.into_bytes());
    assert_eq!(output.auxiliary_outputs.len(), 1);
    let reflection = &output.auxiliary_outputs[0];
    assert_eq!(reflection.name, "reflection.shader-reflection");
    assert_eq!(reflection.type_name, "acacia.shader.shadergraphreflection");
    assert_eq!(
        ShaderGraphReflection::decode(&reflection.bytes).unwrap(),
        compiled.reflection
    );
    assert_eq!(output.debug_symbols, compiled.debug_symbols);
}
