use acacia_core::PortDirection;
use acacia_graph::{GraphValue, descriptor};

use super::NodeKind;
use super::support::{assert_type, compile, connect, document, graph_with, ir_id, lower_graph, node};
use crate::graph_authoring::{ShaderGraphDescriptorKeys as Keys, shader_graph_node_kinds};

struct InputCase {
    name: &'static str,
    ty: &'static str,
    default: GraphValue,
    value: GraphValue,
    constant: NodeKind,
}

fn vec2(name: &'static str, default: [f64; 2], value: [f64; 2]) -> InputCase {
    InputCase {
        name,
        ty: Keys::TYPE_VEC2,
        default: GraphValue::Vec2(default),
        value: GraphValue::Vec2(value),
        constant: NodeKind::ConstVec2(value.map(|component| component as f32)),
    }
}

fn uv(value: [f64; 2]) -> InputCase {
    InputCase {
        name: "UV",
        ty: Keys::TYPE_VEC2,
        default: GraphValue::Enum(descriptor(Keys::DEFAULT_UV0).unwrap().key),
        value: GraphValue::Vec2(value),
        constant: NodeKind::ConstVec2(value.map(|component| component as f32)),
    }
}

fn scalar(name: &'static str, default: f64, value: f64) -> InputCase {
    InputCase {
        name,
        ty: Keys::TYPE_FLOAT,
        default: GraphValue::F64(default),
        value: GraphValue::F64(value),
        constant: NodeKind::ConstFloat(value as f32),
    }
}

struct Case {
    key: &'static str,
    kind: NodeKind,
    inputs: Vec<InputCase>,
    category: &'static str,
    width: u32,
    helper: Option<&'static str>,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            key: Keys::NODE_TILING_OFFSET,
            kind: NodeKind::TilingOffset,
            category: "UV",
            width: 2,
            helper: None,
            inputs: vec![
                uv([0.125, 0.25]),
                vec2("Tiling", [1.0, 1.0], [2.0, 3.0]),
                vec2("Offset", [0.0, 0.0], [0.25, 0.5]),
            ],
        },
        Case {
            key: Keys::NODE_ROTATE,
            kind: NodeKind::Rotate,
            category: "UV",
            width: 2,
            helper: Some("sg_rotate_uv"),
            inputs: vec![
                uv([0.125, 0.25]),
                vec2("Center", [0.5, 0.5], [0.25, 0.75]),
                scalar("Angle", 0.0, 0.75),
            ],
        },
        Case {
            key: Keys::NODE_NOISE_PERLIN,
            kind: NodeKind::NoisePerlin,
            category: "Noise",
            width: 1,
            helper: Some("perlin_noise"),
            inputs: vec![uv([0.125, 0.25]), scalar("Scale", 1.0, 8.0)],
        },
        Case {
            key: Keys::NODE_CHECKERBOARD,
            kind: NodeKind::Checkerboard,
            category: "Noise",
            width: 1,
            helper: Some("sg_checker"),
            inputs: vec![uv([0.125, 0.25]), scalar("Scale", 1.0, 8.0)],
        },
    ]
}

#[test]
fn uv_and_procedural_nodes_lower_in_semantic_order_with_typed_results() {
    for case in cases() {
        let definition = shader_graph_node_kinds()
            .into_iter()
            .find(|kind| kind.reference.key.as_str() == case.key)
            .unwrap();
        assert_eq!(definition.category, case.category);
        let inputs: Vec<_> = definition
            .ports
            .iter()
            .filter(|port| port.direction == PortDirection::Input)
            .collect();
        assert_eq!(inputs.len(), case.inputs.len());
        for (port, expected) in inputs.iter().zip(&case.inputs) {
            assert_eq!(port.display_name, expected.name);
            assert_eq!(port.data_type.key.as_str(), expected.ty);
            assert_eq!(port.default_value.as_ref(), Some(&expected.default));
        }
        let output = definition
            .ports
            .iter()
            .find(|port| port.direction == PortDirection::Output)
            .unwrap();
        assert_eq!(
            output.data_type.key.as_str(),
            if case.width == 2 {
                Keys::TYPE_VEC2
            } else {
                Keys::TYPE_FLOAT
            }
        );

        let mut candidate = node(case.key);
        for (port, expected) in candidate
            .ports
            .iter_mut()
            .filter(|port| port.direction == PortDirection::Input)
            .zip(&case.inputs)
        {
            port.default_value = Some(expected.value.clone());
        }
        let mut graph = graph_with(&candidate);
        candidate.ports.reverse();
        for port in &mut candidate.ports {
            port.order = -port.order;
        }
        graph.nodes[0] = candidate.clone();
        let lowered = lower_graph(&graph).unwrap();
        let id = ir_id(&lowered, &candidate);
        assert_eq!(
            lowered.ir.nodes.iter().find(|node| node.id == id).unwrap().kind,
            case.kind
        );
        for (index, expected) in case.inputs.iter().enumerate() {
            let edge = lowered
                .ir
                .edges
                .iter()
                .find(|edge| edge.target_node == id && edge.target_port == index as u32)
                .unwrap();
            assert_eq!(edge.source_port, 0);
            assert_eq!(
                lowered
                    .ir
                    .nodes
                    .iter()
                    .find(|node| node.id == edge.source_node)
                    .unwrap()
                    .kind,
                expected.constant
            );
        }
        let compiled = compile(&lowered);
        assert_type(&compiled, &format!("n{id}"), case.width);
        if let Some(helper) = case.helper {
            assert!(compiled.wgsl.contains(&format!("fn {helper}(")));
        }
    }
}

#[test]
fn uv_and_procedural_palette_defaults_compile_without_input_edges() {
    for case in cases() {
        let candidate = node(case.key);
        let graph = graph_with(&candidate);
        let lowered = lower_graph(&graph).unwrap();
        let id = ir_id(&lowered, &candidate);
        assert_eq!(
            lowered.ir.edges.iter().filter(|edge| edge.target_node == id).count(),
            case.inputs.len()
        );
        assert_type(&compile(&lowered), &format!("n{id}"), case.width);
    }
}

#[test]
fn vertex_uv_can_flow_through_both_transforms_into_procedural_nodes() {
    let uv = node(Keys::NODE_VERTEX_UV);
    let tiling = node(Keys::NODE_TILING_OFFSET);
    let rotate = node(Keys::NODE_ROTATE);
    let perlin = node(Keys::NODE_NOISE_PERLIN);
    let checker = node(Keys::NODE_CHECKERBOARD);
    let add = node(Keys::NODE_ADD);
    let output = node(Keys::NODE_OUTPUT_UNLIT);
    let mut graph = document();
    for (source, from, target, to) in [
        (&uv, 0, &tiling, 0),
        (&tiling, 3, &rotate, 0),
        (&rotate, 3, &perlin, 0),
        (&rotate, 3, &checker, 0),
        (&perlin, 2, &add, 0),
        (&checker, 2, &add, 1),
        (&add, 2, &output, 0),
    ] {
        connect(&mut graph, source, from, target, to);
    }
    graph.nodes = vec![uv, tiling, rotate, perlin, checker, add, output];
    let compiled = compile(&lower_graph(&graph).unwrap());
    assert!(compiled.warnings.is_empty(), "{:?}", compiled.warnings);
}
