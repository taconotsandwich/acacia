use acacia_core::AssetId;
use acacia_core::{PortCapacity, PortDirection, VariableScope};
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext, GraphCompileFailure,
    GraphCompileOutput, GraphCompiler, GraphDocument, GraphEdge, GraphElementId, GraphEndpoint, GraphId, GraphNode,
    GraphPort, GraphTargetProfile, GraphValue, GraphVariable, NodeId, PortId, VariableId, descriptor,
};
use acacia_shader::{
    SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphCompiler, ShaderGraphDescriptorKeys as Keys, shader_graph_domain,
};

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

fn compile(graph: &GraphDocument) -> Result<(GraphCompileOutput, acacia_graph::GraphDiagnostics), GraphCompileFailure> {
    let target = GraphTargetProfile::default();
    let mut resolver = Resolver;
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    let output = ShaderGraphCompiler::new().compile(graph, &mut context)?;
    let (_, diagnostics) = context.finish();
    Ok((output, diagnostics))
}

fn reference(key: &str) -> DescriptorRef {
    descriptor(key).unwrap()
}

fn port(definition: &str, data_type: &str, direction: PortDirection, order: i32) -> GraphPort {
    GraphPort {
        id: PortId::new(),
        definition: reference(definition),
        direction,
        data_type: reference(data_type),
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
        kind: reference(kind),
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

fn edge(from_node: &GraphNode, from: PortId, to_node: &GraphNode, to: PortId) -> GraphEdge {
    GraphEdge {
        id: EdgeId::new(),
        kind: reference(Keys::EDGE_VALUE),
        from: GraphEndpoint {
            node: from_node.id,
            port: Some(from),
        },
        to: GraphEndpoint {
            node: to_node.id,
            port: Some(to),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    }
}

fn input_variable(name: &str, data_type: &str, order: i32) -> GraphVariable {
    GraphVariable {
        id: VariableId::new(),
        name: name.to_string(),
        data_type: reference(data_type),
        scope: VariableScope::Input,
        default_value: None,
        order,
        extensions: Default::default(),
    }
}

fn document() -> GraphDocument {
    GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION)
}

struct SampleGraph {
    graph: GraphDocument,
    add_b: PortId,
}

fn unlit_parameter_sample() -> SampleGraph {
    let mut graph = document();
    let tint = input_variable("Tint", Keys::TYPE_COLOR, 0);

    let parameter_out = port(Keys::PORT_PARAMETER_VALUE, Keys::TYPE_COLOR, PortDirection::Output, 0);
    let mut parameter = node(Keys::NODE_PARAMETER, vec![parameter_out.clone()]);
    parameter
        .properties
        .insert(reference(Keys::PROPERTY_VARIABLE).key, GraphValue::Variable(tint.id));

    let constant_out = port(
        Keys::PORT_CONSTANT_COLOR_VALUE,
        Keys::TYPE_COLOR,
        PortDirection::Output,
        0,
    );
    let mut constant = node(Keys::NODE_CONSTANT_COLOR, vec![constant_out.clone()]);
    constant.properties.insert(
        reference(Keys::PROPERTY_VALUE).key,
        GraphValue::Color([0.1, 0.2, 0.3, 1.0]),
    );

    let add_a = port(Keys::PORT_ARITHMETIC_A, Keys::TYPE_COLOR, PortDirection::Input, 0);
    let add_b = port(Keys::PORT_ARITHMETIC_B, Keys::TYPE_COLOR, PortDirection::Input, 1);
    let add_out = port(Keys::PORT_ARITHMETIC_RESULT, Keys::TYPE_COLOR, PortDirection::Output, 2);
    let add = node(Keys::NODE_ADD, vec![add_a.clone(), add_b.clone(), add_out.clone()]);

    let output_color = port(Keys::PORT_UNLIT_COLOR, Keys::TYPE_COLOR, PortDirection::Input, 0);
    let output = node(Keys::NODE_OUTPUT_UNLIT, vec![output_color.clone()]);

    graph.edges = vec![
        edge(&parameter, parameter_out.id, &add, add_a.id),
        edge(&constant, constant_out.id, &add, add_b.id),
        edge(&add, add_out.id, &output, output_color.id),
    ];
    graph.nodes = vec![parameter, constant, add, output];
    graph.variables = vec![tint];

    SampleGraph { graph, add_b: add_b.id }
}

#[test]
fn compiles_small_parameter_arithmetic_graph_to_runtime_shader_bytes() {
    let sample = unlit_parameter_sample();
    let (output, diagnostics) = compile(&sample.graph).expect("sample graph compiles");
    let wgsl = std::str::from_utf8(&output.bytes).unwrap();

    assert_eq!(output.type_name, "acacia.shader.shader");
    assert!(wgsl.contains("struct MaterialUniforms"));
    assert!(wgsl.contains("Tint: vec4<f32>"));
    assert!(wgsl.contains("fn fs_main"));
    assert!(!output.debug_symbols.is_empty());
    assert!(
        sample
            .graph
            .nodes
            .iter()
            .all(|node| { output.debug_symbols.contains_key(&GraphElementId::Node(node.id)) })
    );
    assert!(diagnostics.is_empty());
}

#[test]
fn repeated_compilation_is_deterministic() {
    let sample = unlit_parameter_sample();
    let (first, _) = compile(&sample.graph).unwrap();
    let (second, _) = compile(&sample.graph).unwrap();
    assert_eq!(first.bytes, second.bytes);
    assert_eq!(first.debug_symbols, second.debug_symbols);
}

#[test]
fn source_declaration_order_does_not_change_output() {
    let sample = unlit_parameter_sample();
    let mut reordered = sample.graph.clone();
    reordered.nodes.reverse();
    reordered.edges.reverse();
    reordered.variables.reverse();
    for node in &mut reordered.nodes {
        node.ports.reverse();
    }

    let (ordered, _) = compile(&sample.graph).unwrap();
    let (shuffled, _) = compile(&reordered).unwrap();
    assert_eq!(ordered.bytes, shuffled.bytes);
    assert_eq!(ordered.debug_symbols, shuffled.debug_symbols);
}

#[test]
fn missing_input_diagnostic_points_to_source_port() {
    let mut sample = unlit_parameter_sample();
    sample.graph.edges.retain(|edge| edge.to.port != Some(sample.add_b));

    let failure = match compile(&sample.graph) {
        Ok(_) => panic!("missing arithmetic input should fail"),
        Err(failure) => failure,
    };
    let diagnostic = failure
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "shader.compile.missing_input")
        .expect("mapped missing-input diagnostic");
    assert_eq!(diagnostic.element, Some(GraphElementId::Port(sample.add_b)));
}

#[test]
fn texture_sample_can_feed_pbr_output() {
    let mut graph = document();
    let texture = input_variable("BaseColor", Keys::TYPE_TEXTURE_2D, 0);

    let texture_out = port(
        Keys::PORT_PARAMETER_VALUE,
        Keys::TYPE_TEXTURE_2D,
        PortDirection::Output,
        0,
    );
    let mut parameter = node(Keys::NODE_PARAMETER, vec![texture_out.clone()]);
    parameter
        .properties
        .insert(reference(Keys::PROPERTY_VARIABLE).key, GraphValue::Variable(texture.id));

    let uv_out = port(Keys::PORT_VERTEX_UV_VALUE, Keys::TYPE_VEC2, PortDirection::Output, 0);
    let uv = node(Keys::NODE_VERTEX_UV, vec![uv_out.clone()]);

    let sample_texture = port(
        Keys::PORT_SAMPLE_TEXTURE,
        Keys::TYPE_TEXTURE_2D,
        PortDirection::Input,
        0,
    );
    let sample_uv = port(Keys::PORT_SAMPLE_UV, Keys::TYPE_VEC2, PortDirection::Input, 1);
    let sample_color = port(Keys::PORT_SAMPLE_COLOR, Keys::TYPE_COLOR, PortDirection::Output, 2);
    let sample = node(
        Keys::NODE_SAMPLE_TEXTURE_2D,
        vec![sample_texture.clone(), sample_uv.clone(), sample_color.clone()],
    );

    let albedo = port(Keys::PORT_PBR_ALBEDO, Keys::TYPE_COLOR, PortDirection::Input, 0);
    let output = node(Keys::NODE_OUTPUT_PBR, vec![albedo.clone()]);

    graph.edges = vec![
        edge(&parameter, texture_out.id, &sample, sample_texture.id),
        edge(&uv, uv_out.id, &sample, sample_uv.id),
        edge(&sample, sample_color.id, &output, albedo.id),
    ];
    graph.nodes = vec![parameter, uv, sample, output];
    graph.variables = vec![texture];

    let (compiled, _) = compile(&graph).expect("texture PBR graph compiles");
    let wgsl = std::str::from_utf8(&compiled.bytes).unwrap();
    assert!(wgsl.contains("textureSample("));
    assert!(wgsl.contains("texture_2d<f32>"));
    assert!(wgsl.contains("struct GBufferOutput"));
}

fn compile_error(graph: &GraphDocument) -> GraphCompileFailure {
    match compile(graph) {
        Ok(_) => panic!("the graph compiled, but it must be rejected"),
        Err(failure) => failure,
    }
}

#[test]
fn a_vertex_uv_node_rejects_a_port_it_does_not_define() {
    let mut graph = document();
    let foreign = port(Keys::PORT_SAMPLE_UV, Keys::TYPE_VEC2, PortDirection::Output, 0);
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
    let value = port(
        Keys::PORT_CONSTANT_FLOAT_VALUE,
        Keys::TYPE_FLOAT,
        PortDirection::Output,
        0,
    );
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
    let wgsl = std::str::from_utf8(&compiled.bytes).unwrap();
    let symbol = &compiled.debug_symbols[&GraphElementId::Node(constant_id)];
    assert!(wgsl.contains(&format!("let {symbol} = 0.25;")), "{wgsl}");
    assert!(
        wgsl.contains(&format!("out.metallic_roughness = vec2<f32>(0.0, {symbol});")),
        "{wgsl}"
    );
}

#[test]
fn a_vec4_parameter_feeds_an_unlit_color() {
    let mut graph = document();
    let glow = input_variable("Glow", Keys::TYPE_VEC4, 0);
    let parameter_out = port(Keys::PORT_PARAMETER_VALUE, Keys::TYPE_VEC4, PortDirection::Output, 0);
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
    let wgsl = std::str::from_utf8(&compiled.bytes).unwrap();
    assert!(wgsl.contains("Glow: vec4<f32>"), "{wgsl}");
    assert!(diagnostics.is_empty());
}

#[test]
fn a_vec2_constant_keeps_both_components() {
    let mut graph = document();
    let mask = input_variable("Mask", Keys::TYPE_TEXTURE_2D, 0);
    let texture_out = port(
        Keys::PORT_PARAMETER_VALUE,
        Keys::TYPE_TEXTURE_2D,
        PortDirection::Output,
        0,
    );
    let mut parameter = node(Keys::NODE_PARAMETER, vec![texture_out.clone()]);
    parameter
        .properties
        .insert(reference(Keys::PROPERTY_VARIABLE).key, GraphValue::Variable(mask.id));

    let uv_out = port(
        Keys::PORT_CONSTANT_VEC2_VALUE,
        Keys::TYPE_VEC2,
        PortDirection::Output,
        0,
    );
    let mut uv = node(Keys::NODE_CONSTANT_VEC2, vec![uv_out.clone()]);
    uv.properties
        .insert(reference(Keys::PROPERTY_VALUE).key, GraphValue::Vec2([0.25, 0.75]));

    let sample_texture = port(
        Keys::PORT_SAMPLE_TEXTURE,
        Keys::TYPE_TEXTURE_2D,
        PortDirection::Input,
        0,
    );
    let sample_uv = port(Keys::PORT_SAMPLE_UV, Keys::TYPE_VEC2, PortDirection::Input, 1);
    let sample_color = port(Keys::PORT_SAMPLE_COLOR, Keys::TYPE_COLOR, PortDirection::Output, 2);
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
    let wgsl = std::str::from_utf8(&compiled.bytes).unwrap();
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
