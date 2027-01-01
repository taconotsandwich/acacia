use acacia_shader::ShaderGraphValue;

use super::*;

fn compile_error(graph: &GraphDocument) -> GraphCompileError {
    match compile(graph) {
        Ok(_) => panic!("the graph compiled, but it must be rejected"),
        Err(failure) => failure,
    }
}

#[test]
fn a_vertex_uv_node_rejects_a_port_it_does_not_define() {
    let mut graph = document();
    let foreign = port(Keys::PORT_INPUT_0, Keys::TYPE_VEC2, PortDirection::Output, 0);
    let uv = node(Keys::NODE_VERTEX_UV, vec![foreign.clone()]);
    let output = node(Keys::NODE_OUTPUT_UNLIT, vec![]);
    graph.nodes = vec![uv, output];

    let failure = compile_error(&graph);
    let diagnostic = failure
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "shader.port_unknown")
        .expect("the foreign port is reported");
    assert_eq!(diagnostic.element, Some(GraphElementId::Port(foreign.id)));
}

#[test]
fn a_pbr_output_takes_its_roughness_from_the_roughness_port() {
    let mut graph = document();
    let value = port(Keys::PORT_OUTPUT, Keys::TYPE_FLOAT, PortDirection::Output, 0);
    let mut constant = node(Keys::NODE_CONSTANT_FLOAT, vec![value.clone()]);
    constant
        .properties
        .insert(reference(Keys::PROPERTY_VALUE).key, GraphValue::F64(0.25));
    let roughness = port(Keys::PORT_PBR_ROUGHNESS, Keys::TYPE_FLOAT, PortDirection::Input, 0);
    let output = node(Keys::NODE_OUTPUT_PBR, vec![roughness.clone()]);
    graph.edges = vec![edge(&constant, value.id, &output, roughness.id)];
    let constant_id = constant.id;
    graph.nodes = vec![constant, output];

    let (compiled, _) = compile(&graph).expect("a roughness-only PBR graph compiles");
    let wgsl = &compiled.wgsl;
    let symbol = &compiled.debug_symbols[&GraphElementId::Node(constant_id)];
    assert!(wgsl.contains(&format!("let {symbol} = 0.25;")), "{wgsl}");
    // pbr_surface_base takes the metallic argument, then the roughness.
    assert!(
        wgsl.contains(&format!("        0.0,\n        max({symbol}, 0.04),\n")),
        "{wgsl}"
    );
}

#[test]
fn a_vec4_parameter_feeds_an_unlit_color() {
    let mut graph = document();
    let glow = input_variable("Glow", Keys::TYPE_VEC4, 0);
    let parameter_out = port(Keys::PORT_OUTPUT, Keys::TYPE_VEC4, PortDirection::Output, 0);
    let mut parameter = node(Keys::NODE_PARAMETER, vec![parameter_out.clone()]);
    parameter
        .properties
        .insert(reference(Keys::PROPERTY_VARIABLE).key, GraphValue::Variable(glow.id));
    let color = port(Keys::PORT_UNLIT_COLOR, Keys::TYPE_COLOR, PortDirection::Input, 0);
    let output = node(Keys::NODE_OUTPUT_UNLIT, vec![color.clone()]);
    graph.edges = vec![edge(&parameter, parameter_out.id, &output, color.id)];
    graph.nodes = vec![parameter, output];
    graph.variables = vec![glow];

    let (compiled, diagnostics) = compile(&graph).expect("a vec4 parameter graph compiles");
    let wgsl = &compiled.wgsl;
    assert!(wgsl.contains("= material.Glow;"), "{wgsl}");
    let [glow] = &compiled.reflection.uniforms[..] else {
        panic!("one uniform expected: {:?}", compiled.reflection.uniforms);
    };
    assert_eq!(glow.shader_name, "Glow");
    assert!(matches!(glow.default, ShaderGraphValue::Vec4(_)), "{:?}", glow.default);
    assert!(diagnostics.is_empty());
}

#[test]
fn a_vec2_constant_keeps_both_components() {
    let mut graph = document();
    let mask = input_variable("Mask", Keys::TYPE_TEXTURE_2D, 0);
    let texture_out = port(Keys::PORT_OUTPUT, Keys::TYPE_TEXTURE_2D, PortDirection::Output, 0);
    let mut parameter = node(Keys::NODE_PARAMETER, vec![texture_out.clone()]);
    parameter
        .properties
        .insert(reference(Keys::PROPERTY_VARIABLE).key, GraphValue::Variable(mask.id));

    let uv_out = port(Keys::PORT_OUTPUT, Keys::TYPE_VEC2, PortDirection::Output, 0);
    let mut uv = node(Keys::NODE_CONSTANT_VEC2, vec![uv_out.clone()]);
    uv.properties
        .insert(reference(Keys::PROPERTY_VALUE).key, GraphValue::Vec2([0.25, 0.75]));

    let sample_texture = port(Keys::PORT_INPUT_0, Keys::TYPE_TEXTURE_2D, PortDirection::Input, 0);
    let sample_uv = port(Keys::PORT_INPUT_1, Keys::TYPE_VEC2, PortDirection::Input, 1);
    let sample_color = port(Keys::PORT_OUTPUT, Keys::TYPE_COLOR, PortDirection::Output, 2);
    let sample = node(
        Keys::NODE_SAMPLE_TEXTURE_2D,
        vec![sample_texture.clone(), sample_uv.clone(), sample_color.clone()],
    );
    let color = port(Keys::PORT_UNLIT_COLOR, Keys::TYPE_COLOR, PortDirection::Input, 0);
    let output = node(Keys::NODE_OUTPUT_UNLIT, vec![color.clone()]);

    graph.edges = vec![
        edge(&parameter, texture_out.id, &sample, sample_texture.id),
        edge(&uv, uv_out.id, &sample, sample_uv.id),
        edge(&sample, sample_color.id, &output, color.id),
    ];
    graph.nodes = vec![parameter, uv, sample, output];
    graph.variables = vec![mask];

    let (compiled, _) = compile(&graph).expect("a constant-UV sample graph compiles");
    let wgsl = &compiled.wgsl;
    assert!(wgsl.contains("vec2<f32>(0.25, 0.75)"), "{wgsl}");
}

#[test]
fn parameters_that_sanitize_alike_get_counting_suffixes() {
    let mut sample = unlit_parameter_sample();
    let names = ["Fade Out", "Fade-Out", "Fade.Out"];
    let variables: Vec<_> = names
        .iter()
        .zip(1..)
        .map(|(name, order)| input_variable(name, Keys::TYPE_FLOAT, order))
        .collect();
    let ids: Vec<_> = variables.iter().map(|variable| variable.id).collect();
    sample.graph.variables.extend(variables);

    let (compiled, _) = compile(&sample.graph).expect("unused float parameters compile");
    let symbols: Vec<_> = ids
        .iter()
        .map(|id| compiled.debug_symbols[&GraphElementId::Variable(*id)].as_str())
        .collect();
    assert_eq!(
        symbols,
        ["material.Fade_Out", "material.Fade_Out_1", "material.Fade_Out_2"]
    );
}
