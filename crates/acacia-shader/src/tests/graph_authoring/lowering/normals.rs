use super::support::{assert_type, compile, connect, document, ir_id, lower_graph, node};
use crate::graph_authoring::{
    ShaderGraphDescriptorKeys as Keys, shader_graph_node_is_polymorphic, shader_graph_node_kinds,
};
use crate::graph_compiler::NodeKind;
use acacia_core::PortDirection;
use acacia_graph::{GraphElementId, GraphValue, descriptor};

struct Case {
    key: &'static str,
    kind: NodeKind,
    inputs: Vec<(&'static str, GraphValue)>,
}

fn cases() -> Vec<Case> {
    let normal = || GraphValue::Vec3([0.0, 0.0, 1.0]);
    vec![
        Case {
            key: Keys::NODE_NORMAL_UNPACK,
            kind: NodeKind::NormalUnpack,
            inputs: vec![
                ("Sample", GraphValue::Color([0.5, 0.5, 1.0, 1.0])),
                ("Strength", GraphValue::F64(1.0)),
            ],
        },
        Case {
            key: Keys::NODE_NORMAL_STRENGTH,
            kind: NodeKind::NormalStrength,
            inputs: vec![("Normal", normal()), ("Strength", GraphValue::F64(1.0))],
        },
        Case {
            key: Keys::NODE_NORMAL_BLEND,
            kind: NodeKind::NormalBlend,
            inputs: vec![("Base", normal()), ("Detail", normal())],
        },
        Case {
            key: Keys::NODE_TANGENT_TO_WORLD,
            kind: NodeKind::TangentToWorld,
            inputs: vec![("Normal", normal())],
        },
    ]
}

#[test]
fn normal_nodes_have_fixed_types_and_flat_normal_defaults() {
    for Case { key, kind, inputs } in cases() {
        assert!(!shader_graph_node_is_polymorphic(key));
        let definition = shader_graph_node_kinds()
            .into_iter()
            .find(|entry| entry.reference.key.as_str() == key)
            .unwrap();
        assert_eq!(definition.category, "Normal");
        assert_eq!(definition.ports.len(), inputs.len() + 1);
        for (index, (name, value)) in inputs.iter().enumerate() {
            assert_eq!(&definition.ports[index].display_name, name);
            assert_eq!(definition.ports[index].default_value.as_ref(), Some(value));
            assert_eq!(definition.ports[index].direction, PortDirection::Input);
        }
        let candidate = node(key);
        let output = node(Keys::NODE_OUTPUT_PBR);
        let mut graph = document();
        connect(&mut graph, &candidate, inputs.len(), &output, 1);
        graph.nodes = vec![candidate.clone(), output];
        let lowered = lower_graph(&graph).unwrap();
        let id = ir_id(&lowered, &candidate);
        assert_eq!(lowered.ir.nodes.iter().find(|node| node.id == id).unwrap().kind, kind);
        assert_eq!(
            lowered.ir.edges.iter().filter(|edge| edge.target_node == id).count(),
            inputs.len()
        );
        let compiled = compile(&lowered);
        assert!(compiled.warnings.is_empty(), "{key}: {:?}", compiled.warnings);
        assert_type(&compiled, &format!("n{id}"), 3);
    }
}

#[test]
fn a_color_can_feed_normal_unpack_and_the_pbr_world_normal() {
    let mut graph = document();
    let sample = node(Keys::NODE_CONSTANT_COLOR);
    let unpack = node(Keys::NODE_NORMAL_UNPACK);
    let strength = node(Keys::NODE_NORMAL_STRENGTH);
    let blend = node(Keys::NODE_NORMAL_BLEND);
    let world = node(Keys::NODE_TANGENT_TO_WORLD);
    let output = node(Keys::NODE_OUTPUT_PBR);
    connect(&mut graph, &sample, 0, &unpack, 0);
    connect(&mut graph, &unpack, 2, &strength, 0);
    connect(&mut graph, &strength, 2, &blend, 0);
    connect(&mut graph, &blend, 2, &world, 0);
    connect(&mut graph, &world, 1, &output, 1);
    graph.nodes = vec![sample, unpack, strength, blend, world, output];
    let lowered = lower_graph(&graph).unwrap();
    let compiled = compile(&lowered);
    assert!(compiled.warnings.is_empty(), "{:?}", compiled.warnings);
}

#[test]
fn normal_nodes_reject_resource_typed_input_ports() {
    for Case { key, inputs, .. } in cases() {
        for index in 0..inputs.len() {
            let mut candidate = node(key);
            let port = candidate.ports[index].id;
            candidate.ports[index].data_type = descriptor(Keys::TYPE_TEXTURE_2D).unwrap();
            let output = node(Keys::NODE_OUTPUT_PBR);
            let mut graph = document();
            connect(&mut graph, &candidate, inputs.len(), &output, 1);
            graph.nodes = vec![candidate, output];
            let Err(failure) = lower_graph(&graph) else {
                panic!("{key} accepted a resource on input {index}");
            };
            assert!(
                failure
                    .diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.code == "shader.port_type"
                        && diagnostic.element == Some(GraphElementId::Port(port)))
            );
        }
    }
}
