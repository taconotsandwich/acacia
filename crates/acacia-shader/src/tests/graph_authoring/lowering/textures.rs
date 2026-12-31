use super::support::{compile, connect, document, lower_graph, node};
use crate::graph_authoring::ShaderGraphDescriptorKeys as Keys;
use acacia_core::{TextureColorSpace, TextureWrapMode, VariableScope};
use acacia_graph::{
    GraphDocument, GraphElementId, GraphSourceDocument, GraphValue, GraphVariable, VariableId, descriptor,
};

fn graph() -> GraphDocument {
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
    parameter.ports[0].definition = descriptor(Keys::PORT_OUTPUT).unwrap();
    parameter.ports[0].data_type = descriptor(Keys::TYPE_TEXTURE_2D).unwrap();
    let sample = node(Keys::NODE_SAMPLE_TEXTURE_2D);
    let output = node(Keys::NODE_OUTPUT_UNLIT);
    connect(&mut graph, &parameter, 0, &sample, 0);
    connect(&mut graph, &sample, 2, &output, 0);
    graph.nodes = vec![parameter, sample, output];
    graph
}

#[test]
fn texture_colour_space_survives_source_lowering_layout_and_reflection() {
    use TextureColorSpace::{Linear, Srgb};
    for (authored, expected) in [(None, Srgb), (Some("srgb"), Srgb), (Some("linear"), Linear)] {
        let mut graph = graph();
        if let Some(value) = authored {
            graph.variables[0]
                .extensions
                .insert(Keys::TEXTURE_COLOR_SPACE.into(), value.into());
        }
        let source = GraphSourceDocument::from_graph(graph).unwrap();
        let parsed = GraphSourceDocument::parse(source.source_bytes()).unwrap();
        let lowered = lower_graph(parsed.graph()).unwrap();
        assert_eq!(lowered.ir.properties[0].texture_color_space, expected);
        let compiled = compile(&lowered);
        assert_eq!(compiled.layout.texture("Map").unwrap().color_space, expected);
        let reflection = compiled.reflection();
        assert_eq!(reflection.textures[0].name, "Map");
        assert_eq!(reflection.textures[0].color_space, expected);
    }
}

#[test]
fn invalid_texture_colour_space_is_reported_on_the_variable() {
    for value in ["Linear".into(), "unknown".into(), false.into(), 1i64.into()] {
        let mut graph = graph();
        let id = graph.variables[0].id;
        graph.variables[0]
            .extensions
            .insert(Keys::TEXTURE_COLOR_SPACE.into(), value);
        let Err(failure) = lower_graph(&graph) else {
            panic!("invalid colour space accepted");
        };
        assert!(
            failure
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "shader.texture_color_space"
                    && diagnostic.element == Some(GraphElementId::Variable(id)))
        );
    }
}

#[test]
fn texture_colour_space_is_rejected_on_scalar_parameters() {
    let mut graph = graph();
    graph.variables[0].data_type = descriptor(Keys::TYPE_FLOAT).unwrap();
    graph.variables[0]
        .extensions
        .insert(Keys::TEXTURE_COLOR_SPACE.into(), "linear".into());
    let Err(failure) = lower_graph(&graph) else {
        panic!("scalar colour space accepted");
    };
    assert!(
        failure
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "shader.texture_color_space"
                && diagnostic.element == Some(GraphElementId::Variable(graph.variables[0].id)))
    );
}

#[test]
fn texture_wrap_mode_survives_source_lowering_layout_and_reflection() {
    use TextureWrapMode::{Clamp, Mirror, Repeat};
    for (authored, expected) in [
        (None, Repeat),
        (Some("repeat"), Repeat),
        (Some("clamp"), Clamp),
        (Some("mirror"), Mirror),
    ] {
        let mut graph = graph();
        if let Some(value) = authored {
            graph.variables[0]
                .extensions
                .insert(Keys::TEXTURE_WRAP.into(), value.into());
        }
        let source = GraphSourceDocument::from_graph(graph).unwrap();
        let parsed = GraphSourceDocument::parse(source.source_bytes()).unwrap();
        let lowered = lower_graph(parsed.graph()).unwrap();
        assert_eq!(lowered.ir.properties[0].texture_wrap_mode, expected);
        let compiled = compile(&lowered);
        assert_eq!(compiled.layout.texture("Map").unwrap().wrap_mode, expected);
        let reflection = compiled.reflection();
        assert_eq!(reflection.textures[0].name, "Map");
        assert_eq!(reflection.textures[0].wrap_mode, expected);
    }
}

#[test]
fn invalid_texture_wrap_mode_is_reported_on_the_variable() {
    for value in ["Repeat".into(), "unknown".into(), false.into(), 1i64.into()] {
        let mut graph = graph();
        let id = graph.variables[0].id;
        graph.variables[0].extensions.insert(Keys::TEXTURE_WRAP.into(), value);
        let Err(failure) = lower_graph(&graph) else {
            panic!("invalid wrap mode accepted");
        };
        assert!(
            failure
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "shader.texture_wrap"
                    && diagnostic.element == Some(GraphElementId::Variable(id)))
        );
    }
}

#[test]
fn texture_wrap_mode_is_rejected_on_scalar_parameters() {
    let mut graph = graph();
    graph.variables[0].data_type = descriptor(Keys::TYPE_FLOAT).unwrap();
    graph.variables[0]
        .extensions
        .insert(Keys::TEXTURE_WRAP.into(), "clamp".into());
    let Err(failure) = lower_graph(&graph) else {
        panic!("scalar wrap mode accepted");
    };
    assert!(
        failure
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "shader.texture_wrap"
                && diagnostic.element == Some(GraphElementId::Variable(graph.variables[0].id)))
    );
}

#[test]
fn nil_texture_parameter_default_lowers_as_unset() {
    let mut graph = graph();
    graph.variables[0].default_value = Some(GraphValue::Asset(acacia_graph::GraphAssetValue {
        asset: acacia_core::AssetId::NIL,
        expected: Some(descriptor(Keys::TYPE_TEXTURE_2D).unwrap()),
    }));
    let lowered = lower_graph(&graph).unwrap();
    assert_eq!(lowered.ir.properties[0].default_value, None);
    let compiled = compile(&lowered);
    assert_eq!(compiled.reflection().textures[0].default_asset, None);
}
