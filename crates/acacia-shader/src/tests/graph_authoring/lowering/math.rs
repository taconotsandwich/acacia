use acacia_core::AssetId;
use acacia_core::PortDirection;
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext, GraphDocument, GraphEdge,
    GraphEndpoint, GraphId, GraphNode, GraphTargetProfile, GraphValue, descriptor,
};

use super::{LoweredGraph, NodeKind, lower};
use crate::graph_authoring::ShaderGraphDescriptorKeys as Keys;
use crate::graph_authoring::{SHADER_GRAPH_DOMAIN_VERSION, shader_graph_domain, shader_graph_node_kinds};
use crate::graph_compiler::compile_graph;

struct MathCase {
    key: &'static str,
    kind: NodeKind,
    inputs: &'static [(&'static str, f64)],
}

fn cases() -> Vec<MathCase> {
    vec![
        MathCase {
            key: Keys::NODE_POWER,
            kind: NodeKind::Power,
            inputs: &[("Base", 0.0), ("Exponent", 1.0)],
        },
        MathCase {
            key: Keys::NODE_MIN,
            kind: NodeKind::Min,
            inputs: &[("A", 0.0), ("B", 0.0)],
        },
        MathCase {
            key: Keys::NODE_MAX,
            kind: NodeKind::Max,
            inputs: &[("A", 0.0), ("B", 0.0)],
        },
        MathCase {
            key: Keys::NODE_STEP,
            kind: NodeKind::Step,
            inputs: &[("Edge", 0.0), ("In", 0.0)],
        },
        MathCase {
            key: Keys::NODE_ATAN2,
            kind: NodeKind::ATan2,
            inputs: &[("Y", 0.0), ("X", 1.0)],
        },
        MathCase {
            key: Keys::NODE_SQRT,
            kind: NodeKind::Sqrt,
            inputs: &[("In", 0.0)],
        },
        MathCase {
            key: Keys::NODE_ABS,
            kind: NodeKind::Abs,
            inputs: &[("In", 0.0)],
        },
        MathCase {
            key: Keys::NODE_NEGATE,
            kind: NodeKind::Negate,
            inputs: &[("In", 0.0)],
        },
        MathCase {
            key: Keys::NODE_ONE_MINUS,
            kind: NodeKind::OneMinus,
            inputs: &[("In", 0.0)],
        },
        MathCase {
            key: Keys::NODE_SATURATE,
            kind: NodeKind::Saturate,
            inputs: &[("In", 0.0)],
        },
        MathCase {
            key: Keys::NODE_SIN,
            kind: NodeKind::Sin,
            inputs: &[("In", 0.0)],
        },
        MathCase {
            key: Keys::NODE_COS,
            kind: NodeKind::Cos,
            inputs: &[("In", 0.0)],
        },
        MathCase {
            key: Keys::NODE_TAN,
            kind: NodeKind::Tan,
            inputs: &[("In", 0.0)],
        },
        MathCase {
            key: Keys::NODE_ASIN,
            kind: NodeKind::ASin,
            inputs: &[("In", 0.0)],
        },
        MathCase {
            key: Keys::NODE_ACOS,
            kind: NodeKind::ACos,
            inputs: &[("In", 0.0)],
        },
        MathCase {
            key: Keys::NODE_LERP,
            kind: NodeKind::Lerp,
            inputs: &[("A", 0.0), ("B", 1.0), ("T", 0.0)],
        },
        MathCase {
            key: Keys::NODE_CLAMP,
            kind: NodeKind::Clamp,
            inputs: &[("In", 0.0), ("Min", 0.0), ("Max", 1.0)],
        },
        MathCase {
            key: Keys::NODE_SMOOTH_STEP,
            kind: NodeKind::SmoothStep,
            inputs: &[("Edge 1", 0.0), ("Edge 2", 1.0), ("In", 0.0)],
        },
    ]
}

fn palette_node(key: &str) -> GraphNode {
    shader_graph_node_kinds()
        .into_iter()
        .find(|definition| definition.reference.key.as_str() == key)
        .unwrap()
        .instantiate([0.0, 0.0], None)
        .unwrap()
}

struct Resolver;

impl GraphAssetResolver for Resolver {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Ok(asset)
    }
}

fn lower_node(candidate: GraphNode) -> (LoweredGraph, u32) {
    let candidate_id = candidate.id;
    let output = palette_node(Keys::NODE_OUTPUT_UNLIT);
    let mut graph = GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION);
    let candidate_output = candidate
        .ports
        .iter()
        .find(|port| port.direction == PortDirection::Output)
        .unwrap();
    let (source_node, source_port) = if candidate_output.data_type.key.as_str() == Keys::TYPE_VEC2 {
        let mut adapter = palette_node(Keys::NODE_NOISE_VALUE);
        adapter.ports[1].default_value = Some(GraphValue::F64(1.0));
        graph.edges.push(GraphEdge {
            id: EdgeId::new(),
            kind: descriptor(Keys::EDGE_VALUE).unwrap(),
            from: GraphEndpoint {
                node: candidate.id,
                port: Some(candidate_output.id),
            },
            to: GraphEndpoint {
                node: adapter.id,
                port: Some(adapter.ports[0].id),
            },
            order: None,
            properties: Default::default(),
            extensions: Default::default(),
        });
        let source = (adapter.id, adapter.ports[2].id);
        graph.nodes.push(adapter);
        source
    } else {
        (candidate.id, candidate_output.id)
    };
    graph.edges.push(GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_VALUE).unwrap(),
        from: GraphEndpoint {
            node: source_node,
            port: Some(source_port),
        },
        to: GraphEndpoint {
            node: output.id,
            port: Some(output.ports[0].id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    });
    graph.nodes.extend([candidate, output]);
    let target = GraphTargetProfile::default();
    let mut resolver = Resolver;
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    let lowered = lower(&graph, &mut context).expect("math graph lowers");
    let ir_id = lowered
        .source_node_by_ir
        .iter()
        .find_map(|(ir, source)| (*source == candidate_id).then_some(*ir))
        .unwrap();
    (lowered, ir_id)
}

fn assert_input_constants(lowered: &LoweredGraph, node: u32, values: &[f64]) {
    for (index, value) in values.iter().enumerate() {
        let edge = lowered
            .ir
            .edges
            .iter()
            .find(|edge| edge.target_node == node && edge.target_port == index as u32)
            .expect("input has an edge");
        assert_eq!(edge.source_port, 0);
        let constant = lowered
            .ir
            .nodes
            .iter()
            .find(|node| node.id == edge.source_node)
            .unwrap();
        assert_eq!(constant.kind, NodeKind::ConstFloat(*value as f32), "input {index}");
    }
}

#[test]
fn math_nodes_lower_to_the_expected_operations_and_port_order() {
    for case in cases() {
        let mut candidate = palette_node(case.key);
        let mut values = Vec::new();
        for (index, port) in candidate
            .ports
            .iter_mut()
            .filter(|port| port.direction == PortDirection::Input)
            .enumerate()
        {
            let value = (index + 1) as f64 * 0.25;
            port.default_value = Some(GraphValue::F64(value));
            values.push(value);
        }
        candidate.ports.reverse();
        for port in &mut candidate.ports {
            port.order = -port.order;
        }
        let (lowered, ir_id) = lower_node(candidate);
        assert_eq!(
            lowered.ir.nodes.iter().find(|node| node.id == ir_id).unwrap().kind,
            case.kind,
            "{}",
            case.key
        );
        assert_input_constants(&lowered, ir_id, &values);
        compile_graph(&lowered.ir, &Default::default()).unwrap_or_else(|error| panic!("{}: {error}", case.key));
    }
}

#[test]
fn math_nodes_compile_with_named_palette_defaults() {
    for case in cases() {
        let definition = shader_graph_node_kinds()
            .into_iter()
            .find(|definition| definition.reference.key.as_str() == case.key)
            .unwrap();
        assert_eq!(definition.category, "Math");
        let inputs: Vec<_> = definition
            .ports
            .iter()
            .filter(|port| port.direction == PortDirection::Input)
            .collect();
        assert_eq!(inputs.len(), case.inputs.len(), "{}", case.key);
        for (port, (name, value)) in inputs.iter().zip(case.inputs) {
            assert_eq!(port.display_name, *name, "{}", case.key);
            assert_eq!(port.default_value, Some(GraphValue::F64(*value)), "{}", case.key);
        }
        let (lowered, ir_id) = lower_node(palette_node(case.key));
        let values: Vec<_> = case.inputs.iter().map(|(_, value)| *value).collect();
        assert_input_constants(&lowered, ir_id, &values);
        compile_graph(&lowered.ir, &Default::default()).unwrap_or_else(|error| panic!("{}: {error}", case.key));
    }
}

#[test]
fn math_nodes_compile_with_vector_and_color_inputs() {
    for case in cases() {
        for ty in [Keys::TYPE_VEC2, Keys::TYPE_VEC3, Keys::TYPE_VEC4, Keys::TYPE_COLOR] {
            let mut candidate = palette_node(case.key);
            for (index, port) in candidate.ports.iter_mut().enumerate() {
                if case.key == Keys::NODE_LERP && index == 2 {
                    continue;
                }
                port.data_type = descriptor(ty).unwrap();
                if port.direction == PortDirection::Input {
                    let value = (index + 1) as f64 * 0.25;
                    port.default_value = Some(match ty {
                        Keys::TYPE_VEC2 => GraphValue::Vec2([value; 2]),
                        Keys::TYPE_VEC3 => GraphValue::Vec3([value; 3]),
                        Keys::TYPE_VEC4 => GraphValue::Vec4([value; 4]),
                        Keys::TYPE_COLOR => GraphValue::Color([value; 4]),
                        _ => unreachable!(),
                    });
                }
            }
            let (lowered, _) = lower_node(candidate);
            compile_graph(&lowered.ir, &Default::default())
                .unwrap_or_else(|error| panic!("{} {ty}: {error}", case.key));
        }
    }
}
