use super::*;

#[test]
fn a_subgraph_node_compiles_to_the_body_it_uses() {
    let asset = AssetId::new();
    let instance = subgraph_node(asset, &[("In", Keys::TYPE_FLOAT)], &[("Out", Keys::TYPE_FLOAT)]);
    let mut graph = alpha_from(&instance, "Out");
    let value = constant(0.75);
    connect(
        &mut graph,
        &value,
        Keys::PORT_CONSTANT_FLOAT_VALUE,
        &instance,
        &input_key("In"),
    );
    graph.nodes.push(value);
    let mut library = Library::default().with(asset, scale_subgraph());

    let compiled = compile(&graph, &mut library).unwrap();

    assert!(compiled.output.wgsl.contains("0.75"), "{}", compiled.output.wgsl);
    assert!(compiled.output.wgsl.contains("3.0"), "{}", compiled.output.wgsl);
    assert!(!compiled.output.wgsl.contains("0.25"), "the input is connected");
    assert_eq!(compiled.dependencies, vec![asset]);
    assert!(compiled.diagnostics.is_empty(), "{:#?}", compiled.diagnostics);
    assert!(
        compiled
            .output
            .debug_symbols
            .keys()
            .all(|element| authored(&graph, element)),
        "only authored elements get debug symbols"
    );
}

#[test]
fn an_unconnected_subgraph_input_reads_its_default() {
    let asset = AssetId::new();
    let mut library = Library::default().with(asset, scale_subgraph());
    let mut instance = subgraph_node(asset, &[("In", Keys::TYPE_FLOAT)], &[("Out", Keys::TYPE_FLOAT)]);

    let compiled = compile(&alpha_from(&instance, "Out"), &mut library).unwrap();
    assert!(compiled.output.wgsl.contains("0.25"), "{}", compiled.output.wgsl);

    port_mut(&mut instance, &input_key("In")).default_value = Some(GraphValue::F64(0.5));
    let compiled = compile(&alpha_from(&instance, "Out"), &mut library).unwrap();
    assert!(compiled.output.wgsl.contains("0.5"), "{}", compiled.output.wgsl);
    assert!(
        !compiled.output.wgsl.contains("0.25"),
        "the node's default wins over the subgraph's"
    );
}

#[test]
fn subgraph_ports_convert_to_the_types_the_subgraph_declares() {
    let mut body = document();
    let input = variable("In", Keys::TYPE_VEC3, None, 0);
    let reader = subgraph_input(&input);
    let add = palette(Keys::NODE_ADD);
    let output = subgraph_output(&[("Out", Keys::TYPE_VEC3)]);
    for operand in [Keys::PORT_ARITHMETIC_A, Keys::PORT_ARITHMETIC_B] {
        connect(&mut body, &reader, Keys::PORT_SUBGRAPH_INPUT_VALUE, &add, operand);
    }
    connect(
        &mut body,
        &add,
        Keys::PORT_ARITHMETIC_RESULT,
        &output,
        &output_key("Out"),
    );
    body.variables.push(input);
    body.nodes = vec![reader, add, output];
    let asset = AssetId::new();
    let mut library = Library::default().with(asset, body);

    let instance = subgraph_node(asset, &[("In", Keys::TYPE_VEC3)], &[("Out", Keys::TYPE_VEC3)]);
    let mut graph = document();
    let value = constant(0.75);
    let unlit = palette(Keys::NODE_OUTPUT_UNLIT);
    connect(
        &mut graph,
        &value,
        Keys::PORT_CONSTANT_FLOAT_VALUE,
        &instance,
        &input_key("In"),
    );
    connect(
        &mut graph,
        &instance,
        &output_key("Out"),
        &unlit,
        Keys::PORT_UNLIT_COLOR,
    );
    graph.nodes = vec![value, instance, unlit];

    let compiled = compile(&graph, &mut library).unwrap();

    // The Float splats to the Vec3 the subgraph reads, so its Add adds
    // vectors, as it would inside the subgraph.
    assert!(
        compiled.output.wgsl.contains(" = vec3<f32>(n"),
        "{}",
        compiled.output.wgsl
    );
    assert!(compiled.diagnostics.is_empty(), "{:#?}", compiled.diagnostics);
}

#[test]
fn a_texture_input_samples_the_texture_the_graph_connects() {
    let (body, asset) = texture_subgraph();
    let mut library = Library::default().with(asset, body);
    let base = variable(
        "Base",
        Keys::TYPE_TEXTURE_2D,
        Some(GraphValue::Asset(GraphAssetValue {
            asset: AssetId::new(),
            expected: None,
        })),
        0,
    );
    let texture = parameter(&base);
    let instance = subgraph_node(
        asset,
        &[("Albedo", Keys::TYPE_TEXTURE_2D)],
        &[("Out", Keys::TYPE_COLOR)],
    );
    let mut graph = document();
    let unlit = palette(Keys::NODE_OUTPUT_UNLIT);
    connect(
        &mut graph,
        &texture,
        Keys::PORT_PARAMETER_VALUE,
        &instance,
        &input_key("Albedo"),
    );
    connect(
        &mut graph,
        &instance,
        &output_key("Out"),
        &unlit,
        Keys::PORT_UNLIT_COLOR,
    );
    graph.nodes = vec![texture, instance, unlit];
    graph.variables.push(base.clone());

    let compiled = compile(&graph, &mut library).unwrap();

    let symbol = &compiled.output.debug_symbols[&GraphElementId::Variable(base.id)];
    assert!(symbol.ends_with("_texture"), "{symbol}");
    assert!(
        compiled.output.wgsl.contains(symbol.as_str()),
        "{}",
        compiled.output.wgsl
    );
}

#[test]
fn a_texture_input_the_body_samples_must_be_connected() {
    let (body, asset) = texture_subgraph();
    let mut library = Library::default().with(asset, body);
    let instance = subgraph_node(
        asset,
        &[("Albedo", Keys::TYPE_TEXTURE_2D)],
        &[("Out", Keys::TYPE_COLOR)],
    );
    let mut graph = document();
    let unlit = palette(Keys::NODE_OUTPUT_UNLIT);
    connect(
        &mut graph,
        &instance,
        &output_key("Out"),
        &unlit,
        Keys::PORT_UNLIT_COLOR,
    );
    graph.nodes = vec![instance.clone(), unlit];

    let error = only_error(compile(&graph, &mut library).err().unwrap());

    assert_eq!(error.code, "shader.subgraph_input");
    assert_eq!(error.element, Some(GraphElementId::Node(instance.id)));
    assert!(error.message.contains("'Albedo'"), "{}", error.message);
}

#[test]
fn subgraphs_using_subgraphs_inline_all_the_way_down() {
    let inner = AssetId::new();
    let outer = AssetId::new();
    let mut body = document();
    let input = variable("X", Keys::TYPE_FLOAT, None, 0);
    let reader = subgraph_input(&input);
    let scale = subgraph_node(inner, &[("In", Keys::TYPE_FLOAT)], &[("Out", Keys::TYPE_FLOAT)]);
    let output = subgraph_output(&[("Y", Keys::TYPE_FLOAT)]);
    connect(
        &mut body,
        &reader,
        Keys::PORT_SUBGRAPH_INPUT_VALUE,
        &scale,
        &input_key("In"),
    );
    connect(&mut body, &scale, &output_key("Out"), &output, &output_key("Y"));
    body.variables.push(input);
    body.nodes = vec![reader, scale, output];
    let mut library = Library::default().with(inner, scale_subgraph()).with(outer, body);

    let instance = subgraph_node(outer, &[("X", Keys::TYPE_FLOAT)], &[("Y", Keys::TYPE_FLOAT)]);
    let mut graph = alpha_from(&instance, "Y");
    let value = constant(0.75);
    connect(
        &mut graph,
        &value,
        Keys::PORT_CONSTANT_FLOAT_VALUE,
        &instance,
        &input_key("X"),
    );
    graph.nodes.push(value);

    let compiled = compile(&graph, &mut library).unwrap();

    assert!(compiled.output.wgsl.contains("0.75"), "{}", compiled.output.wgsl);
    assert!(compiled.output.wgsl.contains("3.0"), "{}", compiled.output.wgsl);
    let mut expected = vec![inner, outer];
    expected.sort_by_key(AssetId::value);
    assert_eq!(compiled.dependencies, expected);
}

#[test]
fn a_subgraph_that_uses_itself_is_a_cycle() {
    let a = AssetId::new();
    let b = AssetId::new();
    let uses = |asset| {
        let instance = subgraph_node(asset, &[], &[("Out", Keys::TYPE_FLOAT)]);
        let mut body = document();
        let output = subgraph_output(&[("Out", Keys::TYPE_FLOAT)]);
        connect(&mut body, &instance, &output_key("Out"), &output, &output_key("Out"));
        body.nodes = vec![instance, output];
        body
    };
    let mut library = Library::default().with(a, uses(b)).with(b, uses(a));

    let instance = subgraph_node(a, &[], &[("Out", Keys::TYPE_FLOAT)]);
    let error = only_error(compile(&alpha_from(&instance, "Out"), &mut library).err().unwrap());
    assert_eq!(error.code, "shader.subgraph_cycle");
    assert_eq!(error.element, Some(GraphElementId::Node(instance.id)));
    assert_eq!(
        error.message,
        format!("in subgraph {a}: in subgraph {b}: subgraph {a} uses itself")
    );

    let error = only_error(compile_subgraph(&uses(a), a, &mut library).err().unwrap());
    assert_eq!(error.code, "shader.subgraph_cycle");
}

#[test]
fn outputs_nothing_reads_compile_nothing() {
    let mut body = document();
    let input = variable("In", Keys::TYPE_FLOAT, None, 0);
    let reader = subgraph_input(&input);
    let sine = palette(Keys::NODE_SIN);
    let output = subgraph_output(&[("Out", Keys::TYPE_FLOAT), ("Unused", Keys::TYPE_FLOAT)]);
    let value = Keys::PORT_SUBGRAPH_INPUT_VALUE;
    connect(&mut body, &reader, value, &output, &output_key("Out"));
    connect(&mut body, &reader, value, &sine, Keys::PORT_INPUT_0);
    connect(&mut body, &sine, Keys::PORT_OUTPUT, &output, &output_key("Unused"));
    body.variables.push(input);
    body.nodes = vec![reader, sine, output];
    let asset = AssetId::new();
    let mut library = Library::default().with(asset, body.clone());
    assert!(compile_subgraph(&body, asset, &mut library).is_ok());

    let instance = subgraph_node(
        asset,
        &[("In", Keys::TYPE_FLOAT)],
        &[("Out", Keys::TYPE_FLOAT), ("Unused", Keys::TYPE_FLOAT)],
    );
    let compiled = compile(&alpha_from(&instance, "Out"), &mut library).unwrap();

    assert!(compiled.diagnostics.is_empty(), "{:#?}", compiled.diagnostics);
    assert!(!compiled.output.wgsl.contains("sin("), "{}", compiled.output.wgsl);
}

#[test]
fn a_port_the_subgraph_does_not_declare_is_refused() {
    let asset = AssetId::new();
    let mut library = Library::default().with(asset, scale_subgraph());
    let instance = subgraph_node(asset, &[("In", Keys::TYPE_VEC3)], &[("Out", Keys::TYPE_FLOAT)]);

    let error = only_error(compile(&alpha_from(&instance, "Out"), &mut library).err().unwrap());

    assert_eq!(error.code, "shader.subgraph_port");
    assert_eq!(
        error.element,
        Some(GraphElementId::Port(port_id(&instance, &input_key("In"))))
    );
}

#[test]
fn a_subgraph_that_cannot_be_read_is_reported_on_its_node() {
    let asset = AssetId::new();
    let instance = subgraph_node(asset, &[], &[("Out", Keys::TYPE_FLOAT)]);

    let error = only_error(
        compile(&alpha_from(&instance, "Out"), &mut Library::default())
            .err()
            .unwrap(),
    );

    assert_eq!(error.code, "shader.subgraph_unresolved");
    assert_eq!(error.element, Some(GraphElementId::Node(instance.id)));
    assert!(error.message.contains("no such graph"), "{}", error.message);
}

#[test]
fn errors_inside_a_subgraph_show_on_the_node_using_it() {
    let mut body = scale_subgraph();
    body.nodes[1].kind_version = 2;
    let asset = AssetId::new();
    let mut library = Library::default().with(asset, body);
    let instance = subgraph_node(asset, &[("In", Keys::TYPE_FLOAT)], &[("Out", Keys::TYPE_FLOAT)]);

    let failure = compile(&alpha_from(&instance, "Out"), &mut library).err().unwrap();

    assert!(
        failure
            .diagnostics
            .iter()
            .any(|error| error.code == "shader.node_version"),
        "{:#?}",
        failure.diagnostics
    );
    for error in failure.diagnostics.iter() {
        assert_eq!(error.element, Some(GraphElementId::Node(instance.id)));
        assert!(
            error.message.starts_with(&format!("in subgraph {asset}: ")),
            "{}",
            error.message
        );
    }
}

/// A subgraph whose Color output "Out" samples its Texture2D input
/// "Albedo" at the mesh's first UV set.
fn texture_subgraph() -> (GraphDocument, AssetId) {
    let mut body = document();
    let input = variable("Albedo", Keys::TYPE_TEXTURE_2D, None, 0);
    let reader = subgraph_input(&input);
    let sample = palette(Keys::NODE_SAMPLE_TEXTURE_2D);
    let output = subgraph_output(&[("Out", Keys::TYPE_COLOR)]);
    connect(
        &mut body,
        &reader,
        Keys::PORT_SUBGRAPH_INPUT_VALUE,
        &sample,
        Keys::PORT_SAMPLE_TEXTURE,
    );
    connect(&mut body, &sample, Keys::PORT_SAMPLE_COLOR, &output, &output_key("Out"));
    body.variables.push(input);
    body.nodes = vec![reader, sample, output];
    (body, AssetId::new())
}
