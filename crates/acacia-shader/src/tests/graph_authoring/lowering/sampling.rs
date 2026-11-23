use super::support::{assert_type, compile, connect, document, ir_id, lower_graph, node};
use crate::graph_authoring::{
    ShaderGraphDescriptorKeys as Keys, shader_graph_node_is_polymorphic, shader_graph_node_kinds,
};
use crate::graph_compiler::NodeKind;
use acacia_core::PortDirection;
use acacia_core::VariableScope;
use acacia_graph::{GraphDocument, GraphElementId, GraphNode, GraphValue, GraphVariable, VariableId, descriptor};

struct Case {
    key: &'static str,
    kind: NodeKind,
    extra: Vec<(&'static str, GraphValue)>,
}

fn cases() -> [Case; 3] {
    [
        Case {
            key: Keys::NODE_SAMPLE_TEXTURE_2D_LOD,
            kind: NodeKind::Sample2DLod,
            extra: vec![("LOD", GraphValue::F64(0.0))],
        },
        Case {
            key: Keys::NODE_SAMPLE_TEXTURE_2D_GRADIENT,
            kind: NodeKind::Sample2DGradient,
            extra: vec![("DDX", GraphValue::Vec2([0.0; 2])), ("DDY", GraphValue::Vec2([0.0; 2]))],
        },
        Case {
            key: Keys::NODE_SAMPLE_TEXTURE_2D_BIAS,
            kind: NodeKind::Sample2DBias,
            extra: vec![("Bias", GraphValue::F64(0.0))],
        },
    ]
}

fn graph(sample: GraphNode) -> GraphDocument {
    let mut graph = document();
    let variable = VariableId::new();
    graph.variables.push(GraphVariable {
        id: variable,
        name: "Map".into(),
        data_type: descriptor(Keys::TYPE_TEXTURE_2D).unwrap(),
        scope: VariableScope::Input,
        default_value: None,
        order: 0,
        extensions: Default::default(),
    });
    let mut parameter = node(Keys::NODE_CONSTANT_COLOR);
    parameter.kind = descriptor(Keys::NODE_PARAMETER).unwrap();
    parameter.properties.clear();
    parameter.properties.insert(
        descriptor(Keys::PROPERTY_VARIABLE).unwrap().key,
        GraphValue::Variable(variable),
    );
    parameter.ports[0].definition = descriptor(Keys::PORT_PARAMETER_VALUE).unwrap();
    parameter.ports[0].data_type = descriptor(Keys::TYPE_TEXTURE_2D).unwrap();
    let output = node(Keys::NODE_OUTPUT_UNLIT);
    connect(&mut graph, &parameter, 0, &sample, 0);
    connect(&mut graph, &sample, sample.ports.len() - 1, &output, 0);
    graph.nodes = vec![parameter, sample, output];
    graph
}

#[test]
fn sampling_ports_have_fixed_types_names_and_defaults() {
    for Case { key, kind, extra } in cases() {
        let definition = shader_graph_node_kinds()
            .into_iter()
            .find(|kind| kind.reference.key.as_str() == key)
            .unwrap();
        let sample = node(key);
        assert!(!shader_graph_node_is_polymorphic(key));
        assert_eq!(sample.ports.len(), 3 + extra.len());
        assert_eq!(definition.ports[0].display_name, "Texture");
        assert_eq!(sample.ports[0].default_value, None);
        assert_eq!(definition.ports[1].display_name, "UV");
        let default_uv = &sample.ports[1].default_value;
        assert!(matches!(default_uv, Some(GraphValue::Enum(value)) if value.as_str() == Keys::DEFAULT_UV0));
        for (index, (port, (name, default))) in sample.ports[2..].iter().zip(extra).enumerate() {
            assert_eq!(definition.ports[index + 2].display_name, name);
            assert_eq!(port.default_value, Some(default));
        }
        let color = sample.ports.last().unwrap();
        assert_eq!(definition.ports.last().unwrap().display_name, "Color");
        assert_eq!(color.direction, PortDirection::Output);
        assert_eq!(color.data_type.key.as_str(), Keys::TYPE_COLOR);
        let lowered = lower_graph(&graph(sample.clone())).unwrap();
        let id = ir_id(&lowered, &sample);
        assert_eq!(lowered.ir.nodes.iter().find(|node| node.id == id).unwrap().kind, kind);
        let compiled = compile(&lowered);
        assert!(compiled.warnings.is_empty(), "{:?}", compiled.warnings);
        assert_type(&compiled, &format!("n{id}"), 4);
    }
}

#[test]
fn sampling_modes_compile_to_their_naga_sampling_operations() {
    for Case { key, .. } in cases() {
        let sample = node(key);
        let compiled = compile(&lower_graph(&graph(sample)).unwrap());
        let module = naga::front::wgsl::parse_str(&compiled.wgsl).unwrap();
        let entry = module
            .entry_points
            .iter()
            .find(|entry| entry.name == "fs_main")
            .unwrap();
        let levels: Vec<_> = entry
            .function
            .expressions
            .iter()
            .filter_map(|(_, expression)| {
                if let naga::Expression::ImageSample { level, .. } = expression {
                    Some(level)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(levels.len(), 1);
        assert!(
            match key {
                Keys::NODE_SAMPLE_TEXTURE_2D_LOD =>
                    matches!(levels[0], naga::SampleLevel::Exact(_) | naga::SampleLevel::Zero),
                Keys::NODE_SAMPLE_TEXTURE_2D_GRADIENT => matches!(levels[0], naga::SampleLevel::Gradient { .. }),
                Keys::NODE_SAMPLE_TEXTURE_2D_BIAS => matches!(levels[0], naga::SampleLevel::Bias(_)),
                _ => unreachable!(),
            },
            "{key}: {:?}",
            levels[0]
        );
    }
}

#[test]
fn sampling_nodes_reject_incorrect_authored_port_types() {
    for Case { key, .. } in cases() {
        let sample = node(key);
        for (index, port) in sample.ports.iter().enumerate() {
            let mut invalid = sample.clone();
            let ty = if port.data_type.key.as_str() == Keys::TYPE_FLOAT {
                Keys::TYPE_VEC3
            } else {
                Keys::TYPE_FLOAT
            };
            invalid.ports[index].data_type = descriptor(ty).unwrap();
            let Err(failure) = lower_graph(&graph(invalid)) else {
                panic!("{key} accepted {ty} at {index}");
            };
            assert!(
                failure
                    .diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.code == "shader.port_type"
                        && diagnostic.element == Some(GraphElementId::Port(port.id)))
            );
        }
    }
}
