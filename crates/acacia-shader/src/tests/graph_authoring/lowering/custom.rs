use acacia_core::PortDirection;
use acacia_graph::{DynamicPortPolicy, GraphElementId, GraphPort, GraphValue, PortFlags, PortId, descriptor};

use super::NodeKind;
use super::support::{assert_type, compile, connect, document, graph_with, ir_id, lower_graph, node};
use crate::graph_authoring::{ShaderGraphDescriptorKeys as Keys, shader_graph_node_kinds};
use crate::graph_compiler::PortType;

fn body(candidate: &mut acacia_graph::GraphNode, source: &str) {
    candidate.properties.insert(
        descriptor(Keys::PROPERTY_FUNCTION_BODY).unwrap().key,
        GraphValue::String(source.to_string()),
    );
}

fn input(name: &str, ty: &str, value: GraphValue, order: i32) -> GraphPort {
    let mut port = node(Keys::NODE_CUSTOM_FUNCTION).ports.remove(0);
    port.id = PortId::new();
    port.definition = descriptor(&format!("{}.{name}", Keys::PORT_CUSTOM_INPUT_PREFIX)).unwrap();
    port.data_type = descriptor(ty).unwrap();
    port.default_value = Some(value);
    port.order = order;
    port
}

#[test]
fn custom_function_descriptor_instantiates_with_dynamic_typed_ports_and_defaults() {
    let definition = shader_graph_node_kinds()
        .into_iter()
        .find(|kind| kind.reference.key.as_str() == Keys::NODE_CUSTOM_FUNCTION)
        .unwrap();
    assert_eq!(definition.dynamic_ports, DynamicPortPolicy::InputsAndOutputs);
    assert!(
        definition
            .ports
            .iter()
            .all(|port| port.flags.contains(PortFlags::DYNAMIC))
    );
    assert_eq!(definition.ports[0].display_name, "A");
    assert_eq!(definition.ports[1].display_name, "Result");
    assert_eq!(
        definition.ports[1].reference.key.as_str(),
        Keys::PORT_CUSTOM_OUTPUT_RESULT
    );
    let candidate = node(Keys::NODE_CUSTOM_FUNCTION);
    let lowered = lower_graph(&graph_with(&candidate)).unwrap();
    let id = ir_id(&lowered, &candidate);
    let NodeKind::CustomFunction(function) = &lowered.ir.nodes.iter().find(|node| node.id == id).unwrap().kind else {
        panic!("custom IR")
    };
    assert_eq!(function.inputs, [PortType::Float]);
    assert_eq!(function.output, PortType::Float);
    assert!(function.wgsl.contains("(a: f32) -> f32"));
    assert!(function.wgsl.contains("return a;"));
    let edge = lowered
        .ir
        .edges
        .iter()
        .find(|edge| edge.target_node == id && edge.target_port == 0)
        .unwrap();
    assert_eq!(
        lowered
            .ir
            .nodes
            .iter()
            .find(|node| node.id == edge.source_node)
            .unwrap()
            .kind,
        NodeKind::ConstFloat(0.0)
    );
    assert_type(&compile(&lowered), &format!("n{id}"), 1);
}

#[test]
fn custom_functions_use_each_declared_numeric_port_type() {
    for (key, value, ty, width) in [
        (Keys::TYPE_FLOAT, GraphValue::F64(0.25), PortType::Float, 1),
        (Keys::TYPE_VEC2, GraphValue::Vec2([0.25, 0.5]), PortType::Vec2, 2),
        (Keys::TYPE_VEC3, GraphValue::Vec3([0.25, 0.5, 0.75]), PortType::Vec3, 3),
        (
            Keys::TYPE_VEC4,
            GraphValue::Vec4([0.25, 0.5, 0.75, 1.0]),
            PortType::Vec4,
            4,
        ),
        (
            Keys::TYPE_COLOR,
            GraphValue::Color([0.25, 0.5, 0.75, 1.0]),
            PortType::Color,
            4,
        ),
    ] {
        let mut candidate = node(Keys::NODE_CUSTOM_FUNCTION);
        candidate.ports[0].data_type = descriptor(key).unwrap();
        candidate.ports[0].default_value = Some(value);
        candidate.ports[1].data_type = descriptor(key).unwrap();
        body(&mut candidate, "return a * 2.0;");
        let lowered = lower_graph(&graph_with(&candidate)).unwrap();
        let id = ir_id(&lowered, &candidate);
        let NodeKind::CustomFunction(function) = &lowered.ir.nodes.iter().find(|node| node.id == id).unwrap().kind
        else {
            panic!("custom IR")
        };
        assert_eq!(function.inputs, [ty]);
        assert_eq!(function.output, ty);
        assert_type(&compile(&lowered), &format!("n{id}"), width);
    }
}

#[test]
fn dynamic_arguments_follow_declared_order_beyond_five_inputs() {
    let names = ["z", "a", "q", "b", "p9", "p1", "foo", "bar"];
    let mut candidate = node(Keys::NODE_CUSTOM_FUNCTION);
    candidate.ports.retain(|port| port.direction == PortDirection::Output);
    for (index, name) in names.iter().enumerate() {
        candidate.ports.push(input(
            name,
            Keys::TYPE_FLOAT,
            GraphValue::F64(index as f64 + 0.25),
            index as i32,
        ));
    }
    body(
        &mut candidate,
        "return z + a * 2.0 + q * 3.0 + b * 4.0 + p9 * 5.0 + p1 * 6.0 + foo * 7.0 + bar * 8.0;",
    );
    let graph = graph_with(&candidate);
    let mut shuffled = graph.clone();
    shuffled.nodes.reverse();
    for node in &mut shuffled.nodes {
        node.ports.reverse();
    }
    let lowered = lower_graph(&shuffled).unwrap();
    let id = ir_id(&lowered, &candidate);
    let NodeKind::CustomFunction(function) = &lowered.ir.nodes.iter().find(|node| node.id == id).unwrap().kind else {
        panic!("custom IR")
    };
    assert_eq!(function.inputs, vec![PortType::Float; names.len()]);
    assert!(
        function
            .wgsl
            .contains("(z: f32, a: f32, q: f32, b: f32, p9: f32, p1: f32, foo: f32, bar: f32)")
    );
    for index in 0..names.len() {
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
            NodeKind::ConstFloat(index as f32 + 0.25)
        );
    }
    let compiled = compile(&lowered);
    assert_type(&compiled, &format!("n{id}"), 1);
    assert_eq!(compiled.wgsl, compile(&lower_graph(&graph).unwrap()).wgsl);
}

#[test]
fn custom_function_can_have_no_arguments() {
    let mut candidate = node(Keys::NODE_CUSTOM_FUNCTION);
    candidate.ports.retain(|port| port.direction == PortDirection::Output);
    candidate.ports[0].definition = descriptor(&format!("{}.value", Keys::PORT_CUSTOM_OUTPUT_PREFIX)).unwrap();
    body(&mut candidate, "return 0.75;");
    let lowered = lower_graph(&graph_with(&candidate)).unwrap();
    let id = ir_id(&lowered, &candidate);
    let NodeKind::CustomFunction(function) = &lowered.ir.nodes.iter().find(|node| node.id == id).unwrap().kind else {
        panic!("custom IR")
    };
    assert!(function.inputs.is_empty());
    assert_type(&compile(&lowered), &format!("n{id}"), 1);
}

#[test]
fn separate_custom_nodes_keep_their_bodies_and_signatures() {
    let mut vector = node(Keys::NODE_CUSTOM_FUNCTION);
    vector.ports[0].data_type = descriptor(Keys::TYPE_VEC3).unwrap();
    vector.ports[0].default_value = Some(GraphValue::Vec3([0.25, 0.5, 0.75]));
    vector.ports[1].data_type = descriptor(Keys::TYPE_VEC3).unwrap();
    body(&mut vector, "return a * 2.0;");
    let mut scalar = node(Keys::NODE_CUSTOM_FUNCTION);
    body(&mut scalar, "return a + 1.0;");
    let pbr = node(Keys::NODE_OUTPUT_PBR);
    let mut graph = document();
    connect(&mut graph, &vector, 1, &pbr, 1);
    connect(&mut graph, &scalar, 1, &pbr, 2);
    graph.nodes = vec![vector.clone(), scalar.clone(), pbr];
    let lowered = lower_graph(&graph).unwrap();
    let compiled = compile(&lowered);
    assert!(compiled.wgsl.contains("return a * 2.0;"));
    assert!(compiled.wgsl.contains("return a + 1.0;"));
    assert_type(&compiled, &format!("n{}", ir_id(&lowered, &vector)), 3);
    assert_type(&compiled, &format!("n{}", ir_id(&lowered, &scalar)), 1);
}

#[test]
fn invalid_custom_bodies_report_the_body_property() {
    let mut values: Vec<_> = [
        "",
        "return missing;",
        "return vec3<f32>(1.0);",
        "not wgsl",
        "return a; }\nconst unwanted = 1.0;\nfn injected() {",
    ]
    .into_iter()
    .map(|source| Some(GraphValue::String(source.to_string())))
    .collect();
    values.extend([None, Some(GraphValue::F64(1.0))]);
    for value in values {
        let mut candidate = node(Keys::NODE_CUSTOM_FUNCTION);
        let key = descriptor(Keys::PROPERTY_FUNCTION_BODY).unwrap().key;
        if let Some(value) = value {
            candidate.properties.insert(key, value);
        } else {
            candidate.properties.remove(&key);
        }
        let failure = match lower_graph(&graph_with(&candidate)) {
            Ok(_) => panic!("invalid body accepted"),
            Err(failure) => failure,
        };
        assert!(failure.diagnostics.iter().any(|diagnostic| {
            diagnostic.code == "shader.custom_body"
                && diagnostic.element == Some(GraphElementId::Node(candidate.id))
                && diagnostic
                    .property
                    .as_ref()
                    .is_some_and(|property| property.key.as_str() == Keys::PROPERTY_FUNCTION_BODY)
        }));
    }
}

#[test]
fn invalid_custom_signatures_report_their_nodes_or_ports() {
    let mut invalid = Vec::new();
    let mut missing_output = node(Keys::NODE_CUSTOM_FUNCTION);
    missing_output
        .ports
        .retain(|port| port.direction == PortDirection::Input);
    invalid.push(missing_output);
    let mut extra_output = node(Keys::NODE_CUSTOM_FUNCTION);
    let mut output = extra_output.ports[1].clone();
    output.id = PortId::new();
    extra_output.ports.push(output);
    invalid.push(extra_output);
    let mut bad_output = node(Keys::NODE_CUSTOM_FUNCTION);
    bad_output.ports[1].definition = descriptor(Keys::PORT_OUTPUT).unwrap();
    invalid.push(bad_output);
    let mut invalid_output_name = node(Keys::NODE_CUSTOM_FUNCTION);
    invalid_output_name.ports[1].definition =
        descriptor(&format!("{}.bad-out", Keys::PORT_CUSTOM_OUTPUT_PREFIX)).unwrap();
    invalid.push(invalid_output_name);
    let mut duplicate_order = node(Keys::NODE_CUSTOM_FUNCTION);
    duplicate_order
        .ports
        .push(input("b", Keys::TYPE_FLOAT, GraphValue::F64(1.0), 0));
    invalid.push(duplicate_order);
    let mut duplicate_name = node(Keys::NODE_CUSTOM_FUNCTION);
    duplicate_name
        .ports
        .push(input("a", Keys::TYPE_FLOAT, GraphValue::F64(1.0), 1));
    invalid.push(duplicate_name);
    let mut invalid_name = node(Keys::NODE_CUSTOM_FUNCTION);
    invalid_name.ports[0].definition = descriptor(&format!("{}.bad-name", Keys::PORT_CUSTOM_INPUT_PREFIX)).unwrap();
    invalid.push(invalid_name);
    let mut unknown_input = node(Keys::NODE_CUSTOM_FUNCTION);
    unknown_input.ports[0].definition = descriptor(Keys::PORT_INPUT_0).unwrap();
    invalid.push(unknown_input);
    for index in [0, 1] {
        let mut resource = node(Keys::NODE_CUSTOM_FUNCTION);
        resource.ports[index].data_type = descriptor(Keys::TYPE_TEXTURE_2D).unwrap();
        invalid.push(resource);
    }
    for candidate in invalid {
        let mut graph = document();
        graph.nodes = vec![candidate, node(Keys::NODE_OUTPUT_UNLIT)];
        let failure = match lower_graph(&graph) {
            Ok(_) => panic!("invalid custom signature accepted"),
            Err(failure) => failure,
        };
        assert!(
            failure
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "shader.custom_port"
                    || diagnostic.code == "shader.custom_signature")
        );
    }
}
