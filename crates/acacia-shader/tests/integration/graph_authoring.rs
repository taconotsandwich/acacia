use acacia_core::AssetId;
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext,
    GraphCompileFailure, GraphCompileOutput, GraphCompiler, GraphDocument, GraphEdge,
    GraphElementId, GraphEndpoint, GraphId, GraphNode, GraphPort, GraphTargetProfile, GraphValue,
    GraphVariable, NodeId, PortCapacity, PortDirection, PortId, VariableId, VariableScope,
    descriptor,
};
use acacia_shader::{
    SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphCompiler, ShaderGraphDescriptorKeys as Keys,
    shader_graph_domain,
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

fn compile(
    graph: &GraphDocument,
) -> Result<(GraphCompileOutput, acacia_graph::GraphDiagnostics), GraphCompileFailure> {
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
        kind_version: 1,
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
    GraphDocument::new(
        GraphId::new(),
        shader_graph_domain(),
        SHADER_GRAPH_DOMAIN_VERSION,
    )
}

struct SampleGraph {
    graph: GraphDocument,
    add_b: PortId,
}

fn unlit_parameter_sample() -> SampleGraph {
    let mut graph = document();
    let tint = input_variable("Tint", Keys::TYPE_COLOR, 0);

    let parameter_out = port(
        Keys::PORT_PARAMETER_VALUE,
        Keys::TYPE_COLOR,
        PortDirection::Output,
        0,
    );
    let mut parameter = node(Keys::NODE_PARAMETER, vec![parameter_out.clone()]);
    parameter.properties.insert(
        reference(Keys::PROPERTY_VARIABLE).key,
        GraphValue::Variable(tint.id),
    );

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

    let add_a = port(
        Keys::PORT_ARITHMETIC_A,
        Keys::TYPE_COLOR,
        PortDirection::Input,
        0,
    );
    let add_b = port(
        Keys::PORT_ARITHMETIC_B,
        Keys::TYPE_COLOR,
        PortDirection::Input,
        1,
    );
    let add_out = port(
        Keys::PORT_ARITHMETIC_RESULT,
        Keys::TYPE_COLOR,
        PortDirection::Output,
        2,
    );
    let add = node(
        Keys::NODE_ADD,
        vec![add_a.clone(), add_b.clone(), add_out.clone()],
    );

    let output_color = port(
        Keys::PORT_UNLIT_COLOR,
        Keys::TYPE_COLOR,
        PortDirection::Input,
        0,
    );
    let output = node(Keys::NODE_OUTPUT_UNLIT, vec![output_color.clone()]);

    graph.edges = vec![
        edge(&parameter, parameter_out.id, &add, add_a.id),
        edge(&constant, constant_out.id, &add, add_b.id),
        edge(&add, add_out.id, &output, output_color.id),
    ];
    graph.nodes = vec![parameter, constant, add, output];
    graph.variables = vec![tint];

    SampleGraph {
        graph,
        add_b: add_b.id,
    }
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
    assert!(sample.graph.nodes.iter().all(|node| {
        output
            .debug_symbols
            .contains_key(&GraphElementId::Node(node.id))
    }));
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
    sample
        .graph
        .edges
        .retain(|edge| edge.to.port != Some(sample.add_b));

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
    parameter.properties.insert(
        reference(Keys::PROPERTY_VARIABLE).key,
        GraphValue::Variable(texture.id),
    );

    let uv_out = port(
        Keys::PORT_VERTEX_UV_VALUE,
        Keys::TYPE_VEC2,
        PortDirection::Output,
        0,
    );
    let uv = node(Keys::NODE_VERTEX_UV, vec![uv_out.clone()]);

    let sample_texture = port(
        Keys::PORT_SAMPLE_TEXTURE,
        Keys::TYPE_TEXTURE_2D,
        PortDirection::Input,
        0,
    );
    let sample_uv = port(
        Keys::PORT_SAMPLE_UV,
        Keys::TYPE_VEC2,
        PortDirection::Input,
        1,
    );
    let sample_color = port(
        Keys::PORT_SAMPLE_COLOR,
        Keys::TYPE_COLOR,
        PortDirection::Output,
        2,
    );
    let sample = node(
        Keys::NODE_SAMPLE_TEXTURE_2D,
        vec![
            sample_texture.clone(),
            sample_uv.clone(),
            sample_color.clone(),
        ],
    );

    let albedo = port(
        Keys::PORT_PBR_ALBEDO,
        Keys::TYPE_COLOR,
        PortDirection::Input,
        0,
    );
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
