use std::collections::HashSet;

use super::*;
use acacia_graph::NodeKindDescriptor;
use acacia_shader::shader_graph_node_kinds;

#[test]
fn every_palette_node_compiles_deterministically() {
    let mut kinds = HashSet::new();

    for definition in shader_graph_node_kinds() {
        assert!(kinds.insert(definition.reference.key.clone()), "duplicate kind");

        let graph = palette_graph(&definition);
        let (first, first_diagnostics) = compile(&graph).unwrap_or_else(|failure| {
            panic!(
                "palette node '{}' failed compilation: {failure:?}",
                definition.reference.key
            )
        });
        let (second, second_diagnostics) = compile(&graph).unwrap();

        assert_eq!(first.bytes, second.bytes, "{}", definition.reference.key);
        assert_eq!(
            first.debug_symbols, second.debug_symbols,
            "{}",
            definition.reference.key
        );
        assert_eq!(first_diagnostics, second_diagnostics, "{}", definition.reference.key);
        assert!(
            std::str::from_utf8(&first.bytes).unwrap().contains("fn fs_main"),
            "{}",
            definition.reference.key
        );
    }
}

/// The palette's node kind with descriptor key `key`.
fn node_kind(key: &str) -> NodeKindDescriptor {
    shader_graph_node_kinds()
        .into_iter()
        .find(|kind| kind.reference.key.as_str() == key)
        .unwrap()
}

fn palette_graph(definition: &NodeKindDescriptor) -> GraphDocument {
    let mut graph = document();
    let mut candidate = definition
        .instantiate([160.0, 80.0], None)
        .expect("root palette node instantiates");

    if candidate.kind.key.as_str() == Keys::NODE_OUTPUT_UNLIT || candidate.kind.key.as_str() == Keys::NODE_OUTPUT_PBR {
        graph.nodes.push(candidate);
        return graph;
    }

    let mut texture_inputs = Vec::new();
    for input in candidate
        .ports
        .iter_mut()
        .filter(|port| port.direction == PortDirection::Input)
    {
        if input.data_type.key.as_str() == Keys::TYPE_TEXTURE_2D {
            texture_inputs.push(input.id);
        } else {
            input.default_value = Some(default_value(input.data_type.key.as_str()));
        }
    }

    let candidate_output = candidate
        .ports
        .iter()
        .find(|port| port.direction == PortDirection::Output)
        .cloned()
        .expect("non-output palette nodes produce a value");
    let mut nodes = Vec::new();
    let mut edges = Vec::new();

    for texture_input in texture_inputs {
        let (variable, parameter, parameter_output) = texture_parameter();
        graph.variables.push(variable);
        edges.push(edge(&parameter, parameter_output, &candidate, texture_input));
        nodes.push(parameter);
    }

    let (source_node, source_port) = if candidate_output.data_type.key.as_str() == Keys::TYPE_VEC2 {
        let mut adapter = node_kind(Keys::NODE_NOISE_VALUE)
            .instantiate([400.0, 80.0], None)
            .expect("root palette node instantiates");
        let uv_input = adapter.ports[0].id;
        adapter.ports[1].default_value = Some(GraphValue::F64(1.0));
        let adapter_output = adapter
            .ports
            .iter()
            .find(|port| port.direction == PortDirection::Output)
            .unwrap()
            .id;
        edges.push(edge(&candidate, candidate_output.id, &adapter, uv_input));
        nodes.push(candidate.clone());
        (adapter, adapter_output)
    } else {
        (candidate.clone(), candidate_output.id)
    };

    let output = node_kind(Keys::NODE_OUTPUT_UNLIT)
        .instantiate([680.0, 80.0], None)
        .expect("root palette node instantiates");
    let color_input = output.ports[0].id;
    edges.push(edge(&source_node, source_port, &output, color_input));
    if !nodes.iter().any(|node| node.id == candidate.id) {
        nodes.push(candidate);
    }
    if !nodes.iter().any(|node| node.id == source_node.id) {
        nodes.push(source_node);
    }
    nodes.push(output);
    graph.nodes = nodes;
    graph.edges = edges;
    graph
}

fn texture_parameter() -> (GraphVariable, GraphNode, PortId) {
    let variable = input_variable("Texture", Keys::TYPE_TEXTURE_2D, 0);
    let output = port(
        Keys::PORT_PARAMETER_VALUE,
        Keys::TYPE_TEXTURE_2D,
        PortDirection::Output,
        0,
    );
    let mut parameter = node(Keys::NODE_PARAMETER, vec![output.clone()]);
    parameter.properties.insert(
        reference(Keys::PROPERTY_VARIABLE).key,
        GraphValue::Variable(variable.id),
    );
    (variable, parameter, output.id)
}

fn default_value(data_type: &str) -> GraphValue {
    match data_type {
        Keys::TYPE_FLOAT => GraphValue::F64(1.0),
        Keys::TYPE_VEC2 => GraphValue::Vec2([0.5, 0.5]),
        Keys::TYPE_VEC3 => GraphValue::Vec3([0.0, 0.0, 1.0]),
        Keys::TYPE_VEC4 => GraphValue::Vec4([0.25, 0.5, 0.75, 1.0]),
        Keys::TYPE_COLOR => GraphValue::Color([0.25, 0.5, 0.75, 1.0]),
        other => panic!("palette input has unsupported default type '{other}'"),
    }
}

#[test]
fn texture_channels_feed_scalar_pbr_inputs() {
    let mut graph = document();
    let (variable, parameter, texture_output) = texture_parameter();
    let mut sample = node_kind(Keys::NODE_SAMPLE_TEXTURE_2D)
        .instantiate([0.0, 0.0], None)
        .unwrap();
    sample.ports[1].default_value = Some(GraphValue::Vec2([0.5, 0.5]));
    let split = node_kind(Keys::NODE_SPLIT).instantiate([0.0, 0.0], None).unwrap();
    let output = node_kind(Keys::NODE_OUTPUT_PBR).instantiate([0.0, 0.0], None).unwrap();
    graph
        .edges
        .push(edge(&parameter, texture_output, &sample, sample.ports[0].id));
    graph
        .edges
        .push(edge(&sample, sample.ports[2].id, &split, split.ports[0].id));
    for (channel, input) in [(1, 2), (2, 3), (3, 5), (4, 6)] {
        graph
            .edges
            .push(edge(&split, split.ports[channel].id, &output, output.ports[input].id));
    }
    graph.variables.push(variable);
    graph.nodes = vec![parameter, sample, split, output];
    let (compiled, diagnostics) = compile(&graph).expect("texture RGBA channels feed scalar PBR inputs");
    let wgsl = std::str::from_utf8(&compiled.bytes).unwrap();
    assert!(wgsl.contains("textureSample("));
    assert!(wgsl.contains("struct GBufferOutput"));
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn custom_function_dynamic_typed_ports_compile_through_the_public_adapter() {
    let mut definition = node_kind(Keys::NODE_CUSTOM_FUNCTION);
    definition.ports[0].data_type = reference(Keys::TYPE_VEC3);
    definition.ports[0].default_value = Some(GraphValue::Vec3([0.25, 0.5, 0.75]));
    definition.ports[1].data_type = reference(Keys::TYPE_COLOR);
    definition.ports[1].order = 2;
    let mut scale = definition.ports[0].clone();
    scale.reference = reference(&format!("{}.b", Keys::PORT_CUSTOM_INPUT_PREFIX));
    scale.display_name = "Scale".to_string();
    scale.data_type = reference(Keys::TYPE_FLOAT);
    scale.default_value = Some(GraphValue::F64(1.0));
    scale.order = 1;
    definition.ports.insert(1, scale);
    definition.properties[0].default_value = Some(GraphValue::String("return vec4<f32>(a * b, 1.0);".to_string()));
    let graph = palette_graph(&definition);
    let (compiled, diagnostics) = compile(&graph).expect("dynamic custom ports compile through the adapter");
    let wgsl = std::str::from_utf8(&compiled.bytes).unwrap();
    assert!(wgsl.contains("(a: vec3<f32>, b: f32) -> vec4<f32>"));
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}
