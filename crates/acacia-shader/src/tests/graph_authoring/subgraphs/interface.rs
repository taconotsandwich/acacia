use super::super::{ShaderSubgraphDefault, ShaderSubgraphPort, ShaderSubgraphPortType, shader_graph_is_subgraph};
use super::*;
use crate::ShaderGraphValue;

#[test]
fn a_subgraph_publishes_its_interface() {
    let texture = AssetId::new();
    let mut body = document();
    let scale = variable("Scale", Keys::TYPE_FLOAT, Some(GraphValue::F64(0.25)), 0);
    let uv = variable(
        "UV",
        Keys::TYPE_VEC2,
        Some(GraphValue::Enum(descriptor(Keys::DEFAULT_UV0).unwrap().key)),
        1,
    );
    let albedo = variable(
        "Albedo",
        Keys::TYPE_TEXTURE_2D,
        Some(GraphValue::Asset(GraphAssetValue {
            asset: texture,
            expected: None,
        })),
        2,
    );
    let count = variable("Count", Keys::TYPE_INT, None, 3);
    let uv_reader = subgraph_input(&uv);
    let albedo_reader = subgraph_input(&albedo);
    let sample = palette(Keys::NODE_SAMPLE_TEXTURE_2D);
    let mut output = subgraph_output(&[("Color", Keys::TYPE_COLOR), ("Mask", Keys::TYPE_BOOL)]);
    port_mut(&mut output, &output_key("Mask")).default_value = Some(GraphValue::Bool(true));
    let value = Keys::PORT_SUBGRAPH_INPUT_VALUE;
    connect(&mut body, &albedo_reader, value, &sample, Keys::PORT_SAMPLE_TEXTURE);
    connect(&mut body, &uv_reader, value, &sample, Keys::PORT_SAMPLE_UV);
    connect(
        &mut body,
        &sample,
        Keys::PORT_SAMPLE_COLOR,
        &output,
        &output_key("Color"),
    );
    body.variables = vec![count, albedo, uv, scale];
    body.nodes = vec![uv_reader, albedo_reader, sample, output];
    let asset = AssetId::new();

    let compiled = compile_subgraph(&body, asset, &mut Library::default()).unwrap();

    let port = |name: &str, value_type, default| ShaderSubgraphPort {
        name: name.to_owned(),
        value_type,
        default,
    };
    assert_eq!(
        compiled.output,
        ShaderSubgraphInterface {
            inputs: vec![
                port(
                    "Scale",
                    ShaderSubgraphPortType::Float,
                    Some(ShaderSubgraphDefault::Value(ShaderGraphValue::Float(0.25))),
                ),
                port(
                    "UV",
                    ShaderSubgraphPortType::Vec2,
                    Some(ShaderSubgraphDefault::VertexUV0),
                ),
                port(
                    "Albedo",
                    ShaderSubgraphPortType::Texture2D,
                    Some(ShaderSubgraphDefault::Texture2D(texture)),
                ),
                port("Count", ShaderSubgraphPortType::Int, None),
            ],
            outputs: vec![
                port("Color", ShaderSubgraphPortType::Color, None),
                port(
                    "Mask",
                    ShaderSubgraphPortType::Bool,
                    Some(ShaderSubgraphDefault::Value(ShaderGraphValue::Bool(true))),
                ),
            ],
        }
    );
    assert_eq!(compiled.dependencies, vec![texture], "the default texture resolves");
}

#[test]
fn a_subgraph_declares_no_material_properties() {
    let mut body = scale_subgraph();
    let property = variable("Tint", Keys::TYPE_FLOAT, None, 1);
    let reader = parameter(&property);
    body.variables.push(property);
    body.nodes.push(reader.clone());
    let asset = AssetId::new();
    let mut library = Library::default().with(asset, body.clone());

    let error = only_error(compile_subgraph(&body, asset, &mut library).err().unwrap());
    assert_eq!(error.code, "shader.subgraph_property");
    assert_eq!(error.element, Some(GraphElementId::Node(reader.id)));

    let instance = subgraph_node(asset, &[("In", Keys::TYPE_FLOAT)], &[("Out", Keys::TYPE_FLOAT)]);
    let error = only_error(compile(&alpha_from(&instance, "Out"), &mut library).err().unwrap());
    assert_eq!(error.code, "shader.subgraph_property");
    assert_eq!(error.element, Some(GraphElementId::Node(instance.id)));
}

#[test]
fn a_subgraph_shows_its_body_errors_where_they_are() {
    let mut body = scale_subgraph();
    body.nodes[1].kind_version = 2;

    let failure = compile_subgraph(&body, AssetId::new(), &mut Library::default())
        .err()
        .unwrap();

    let error = failure
        .diagnostics
        .iter()
        .find(|error| error.code == "shader.node_version")
        .unwrap();
    assert_eq!(error.element, Some(GraphElementId::Node(body.nodes[1].id)));
}

#[test]
fn a_subgraph_interface_is_checked() {
    let mut body = scale_subgraph();
    let twin = variable("In", Keys::TYPE_VEC2, None, 1);
    body.variables.push(twin.clone());
    let output = body.nodes.last_mut().unwrap();
    output.ports.push(port(
        &output_key("Texture"),
        Keys::TYPE_TEXTURE_2D,
        PortDirection::Input,
        1,
    ));
    let texture_output = output.ports[1].id;

    let failure = compile_subgraph(&body, AssetId::new(), &mut Library::default())
        .err()
        .unwrap();

    let errors = failure
        .diagnostics
        .iter()
        .map(|error| (error.code.as_str(), error.element))
        .collect::<Vec<_>>();
    assert_eq!(
        errors,
        vec![
            ("shader.subgraph_input", Some(GraphElementId::Variable(twin.id))),
            ("shader.subgraph_output", Some(GraphElementId::Port(texture_output))),
        ]
    );
}

#[test]
fn a_subgraph_is_no_material() {
    let error = only_error(compile(&scale_subgraph(), &mut Library::default()).err().unwrap());

    assert_eq!(error.code, "shader.subgraph_document");
}

#[test]
fn only_a_subgraph_reads_subgraph_inputs() {
    let input = variable("In", Keys::TYPE_FLOAT, None, 0);
    let reader = subgraph_input(&input);
    let mut graph = document();
    let unlit = palette(Keys::NODE_OUTPUT_UNLIT);
    connect(
        &mut graph,
        &reader,
        Keys::PORT_SUBGRAPH_INPUT_VALUE,
        &unlit,
        Keys::PORT_UNLIT_ALPHA,
    );
    graph.variables.push(input);
    graph.nodes = vec![reader.clone(), unlit];

    let error = only_error(compile(&graph, &mut Library::default()).err().unwrap());

    assert_eq!(error.code, "shader.subgraph_input_node");
    assert_eq!(error.element, Some(GraphElementId::Node(reader.id)));
}

#[test]
fn whether_a_graph_is_a_subgraph() {
    assert!(shader_graph_is_subgraph(&scale_subgraph()));
    let instance = subgraph_node(AssetId::new(), &[], &[("Out", Keys::TYPE_FLOAT)]);
    assert!(!shader_graph_is_subgraph(&alpha_from(&instance, "Out")));
}
