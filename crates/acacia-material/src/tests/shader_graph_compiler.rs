use super::*;

use acacia_core::AssetId;
use acacia_core::PortCapacity;
use acacia_core::{PortDirection, TextureColorSpace, VariableScope};
use acacia_graph::{
    EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphEdge, GraphEndpoint, GraphId, GraphNode, GraphPort,
    GraphTargetProfile, GraphValue, NodeId, PortId, descriptor,
};
use acacia_graph::{GraphVariable, VariableId};
use acacia_shader::{SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphDescriptorKeys as Keys};

use crate::{
    SHADER_SUBGRAPH_SCHEMA, ShaderSubgraphDecodeError, ShaderSubgraphPortDefault, ShaderSubgraphPortDescriptor,
    ShaderSubgraphValueType,
};

struct AnyAsset;

impl GraphAssetResolver for AnyAsset {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Ok(asset)
    }
}

fn port(definition: &str, data_type: &str, direction: PortDirection) -> GraphPort {
    GraphPort {
        id: PortId::new(),
        definition: descriptor(definition).unwrap(),
        direction,
        data_type: descriptor(data_type).unwrap(),
        capacity: match direction {
            PortDirection::Input => PortCapacity::Single,
            PortDirection::Output => PortCapacity::Multi,
        },
        default_value: None,
        order: 0,
        extensions: Default::default(),
    }
}

fn node(kind: &str, port: GraphPort) -> GraphNode {
    GraphNode {
        id: NodeId::new(),
        kind: descriptor(kind).unwrap(),
        kind_version: 0,
        position: [0.0, 0.0],
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports: vec![port],
        extensions: Default::default(),
    }
}

/// A constant color feeding an unlit output.
fn unlit_graph() -> GraphDocument {
    let color_out = port(Keys::PORT_OUTPUT, Keys::TYPE_COLOR, PortDirection::Output);
    let mut color = node(Keys::NODE_CONSTANT_COLOR, color_out.clone());
    color.properties.insert(
        descriptor(Keys::PROPERTY_VALUE).unwrap().key,
        GraphValue::Color([0.2, 0.4, 0.8, 1.0]),
    );
    let output_color = port(Keys::PORT_UNLIT_COLOR, Keys::TYPE_COLOR, PortDirection::Input);
    let output = node(Keys::NODE_OUTPUT_UNLIT, output_color.clone());
    let edge = GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_VALUE).unwrap(),
        from: GraphEndpoint {
            node: color.id,
            port: Some(color_out.id),
        },
        to: GraphEndpoint {
            node: output.id,
            port: Some(output_color.id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    };
    let mut graph = GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION);
    graph.nodes = vec![color, output];
    graph.edges = vec![edge];
    graph
}

fn material_of(output: &GraphCompileOutput) -> MaterialShaderDescriptor {
    let material = &output.auxiliary_outputs[0];
    assert_eq!(material.name, "material.acaciadata");
    assert_eq!(material.type_name, "acacia.material.materialshader");
    let value = acacia_binary::binary_value::decode(&material.bytes).unwrap();
    acacia_binary::from_value(value).unwrap()
}

#[test]
fn a_compiled_shader_graph_publishes_its_provider_and_material_shader() {
    let graph = unlit_graph();
    let target = GraphTargetProfile::default();
    let mut resolver = AnyAsset;
    let source = AssetId::new();
    let compiled = {
        let mut context = GraphCompileContext::new(&target, &mut resolver);
        compile_shader_graph(&graph, &mut context).unwrap()
    };
    let mut context = GraphCompileContext::new(&target, &mut resolver).with_source_asset(source);
    let output = ShaderGraphCompiler::new().compile(&graph, &mut context).unwrap();

    assert_eq!(output.type_name, "acacia.shader.shader");
    assert_eq!(output.bytes, compiled.wgsl.into_bytes());
    assert_eq!(output.auxiliary_outputs.len(), 1);
    assert_eq!(
        material_of(&output),
        MaterialShaderDescriptor {
            schema: MATERIAL_SHADER_SCHEMA,
            shader: AssetRef::new(source),
            properties: Vec::new(),
            samplers: Vec::new(),
            render: MaterialShaderRenderDescriptor::Unlit,
        }
    );
    assert_eq!(output.debug_symbols, compiled.debug_symbols);
}

#[test]
fn a_shader_graph_needs_its_source_asset_to_publish_a_material() {
    let target = GraphTargetProfile::default();
    let mut resolver = AnyAsset;
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    let failure = ShaderGraphCompiler::new()
        .compile(&unlit_graph(), &mut context)
        .unwrap_err();
    assert!(
        failure
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "shader.material")
    );
}

/// A parameter named `name` of `data_type`, with the variable it reads.
fn parameter(name: &str, data_type: &str) -> (GraphVariable, GraphNode, GraphPort) {
    let variable = VariableId::new();
    let value = port(Keys::PORT_OUTPUT, data_type, PortDirection::Output);
    let mut node = node(Keys::NODE_PARAMETER, value.clone());
    node.properties.insert(
        descriptor(Keys::PROPERTY_VARIABLE).unwrap().key,
        GraphValue::Variable(variable),
    );
    let variable = GraphVariable {
        id: variable,
        name: name.into(),
        data_type: descriptor(data_type).unwrap(),
        scope: VariableScope::Input,
        default_value: None,
        order: 0,
        extensions: Default::default(),
    };
    (variable, node, value)
}

fn value_edge(from: (&GraphNode, &GraphPort), to: (&GraphNode, &GraphPort)) -> GraphEdge {
    GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_VALUE).unwrap(),
        from: GraphEndpoint {
            node: from.0.id,
            port: Some(from.1.id),
        },
        to: GraphEndpoint {
            node: to.0.id,
            port: Some(to.1.id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    }
}

/// The palette's node of kind `key`.
fn palette_node(key: &str) -> GraphNode {
    acacia_shader::shader_graph_node_kinds()
        .into_iter()
        .find(|kind| kind.reference.key.as_str() == key)
        .unwrap()
        .instantiate([0.0, 0.0], None)
        .unwrap()
}

/// `node`'s port of definition `definition`.
fn port_of(node: &GraphNode, definition: &str) -> GraphPort {
    node.ports
        .iter()
        .find(|port| port.definition.key.as_str() == definition)
        .unwrap()
        .clone()
}

/// A PBR graph whose albedo samples a linear texture parameter and whose
/// roughness reads a float parameter, each named so its WGSL name differs.
fn pbr_parameter_graph(texture_default: AssetId) -> GraphDocument {
    let (mut map, map_node, map_out) = parameter("Base Map", Keys::TYPE_TEXTURE_2D);
    map.default_value = Some(GraphValue::Asset(acacia_graph::GraphAssetValue {
        asset: texture_default,
        expected: None,
    }));
    map.extensions.insert(Keys::TEXTURE_COLOR_SPACE.into(), "linear".into());
    let (mut rough, rough_node, rough_out) = parameter("Rough ness", Keys::TYPE_FLOAT);
    rough.default_value = Some(GraphValue::F64(0.25));
    rough.order = 1;

    let sample = palette_node(Keys::NODE_SAMPLE_TEXTURE_2D);
    let sample_texture = port_of(&sample, Keys::PORT_INPUT_0);
    let sample_color = port_of(&sample, Keys::PORT_OUTPUT);
    let output = palette_node(Keys::NODE_OUTPUT_PBR);
    let albedo = port_of(&output, Keys::PORT_PBR_ALBEDO);
    let roughness = port_of(&output, Keys::PORT_PBR_ROUGHNESS);

    let mut graph = GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION);
    graph.edges = vec![
        value_edge((&map_node, &map_out), (&sample, &sample_texture)),
        value_edge((&sample, &sample_color), (&output, &albedo)),
        value_edge((&rough_node, &rough_out), (&output, &roughness)),
    ];
    graph.nodes = vec![map_node, rough_node, sample, output];
    graph.variables = vec![map, rough];
    graph
}

#[test]
fn a_pbr_graph_publishes_named_properties_explicit_samplers_and_no_lobes() {
    let texture = AssetId::new();
    let source = AssetId::new();
    let target = GraphTargetProfile::default();
    let mut resolver = AnyAsset;
    let mut context = GraphCompileContext::new(&target, &mut resolver).with_source_asset(source);
    let output = ShaderGraphCompiler::new()
        .compile(&pbr_parameter_graph(texture), &mut context)
        .unwrap();

    let wgsl = String::from_utf8(output.bytes.clone()).unwrap();
    assert!(wgsl.contains("= material.Rough_ness;"), "{wgsl}");
    assert!(
        wgsl.contains("textureSample(Base_Map_texture, Base_Map_sampler,"),
        "{wgsl}"
    );
    assert!(!wgsl.contains("@binding"), "the engine declares the inputs: {wgsl}");
    assert_eq!(
        material_of(&output),
        MaterialShaderDescriptor {
            schema: MATERIAL_SHADER_SCHEMA,
            shader: AssetRef::new(source),
            properties: vec![
                MaterialPropertyDescriptor {
                    name: "Rough ness".into(),
                    shader_name: Some("Rough_ness".into()),
                    kind: MaterialPropertyKind::Float,
                    default: Some(Value::Float(0.25)),
                    sampler: None,
                    color_space: None,
                },
                MaterialPropertyDescriptor {
                    name: "Base Map".into(),
                    shader_name: Some("Base_Map_texture".into()),
                    kind: MaterialPropertyKind::Texture,
                    sampler: Some("Base_Map_sampler".into()),
                    color_space: Some(TextureColorSpace::Linear),
                    default: Some(Value::Asset(texture)),
                },
            ],
            samplers: vec![MaterialSamplerDescriptor {
                name: "Base_Map_sampler".into(),
                state: TextureSampler {
                    wrap_u: TextureWrapMode::Repeat,
                    wrap_v: TextureWrapMode::Repeat,
                    mag: FilterMode::Linear,
                    min: FilterMode::Linear,
                    mip: FilterMode::Linear,
                },
            }],
            render: MaterialShaderRenderDescriptor::Pbr {
                lobes: MaterialPbrLobes::default(),
            },
        }
    );
}

#[test]
fn texture_wrap_extension_publishes_the_authored_sampler_wrap_mode() {
    let target = GraphTargetProfile::default();
    let mut resolver = AnyAsset;
    for (authored, expected) in [
        ("repeat", TextureWrapMode::Repeat),
        ("clamp", TextureWrapMode::Clamp),
        ("mirror", TextureWrapMode::Mirror),
    ] {
        let mut graph = pbr_parameter_graph(AssetId::new());
        graph.variables[0]
            .extensions
            .insert(Keys::TEXTURE_WRAP.into(), authored.into());
        let mut context = GraphCompileContext::new(&target, &mut resolver).with_source_asset(AssetId::new());
        let output = ShaderGraphCompiler::new().compile(&graph, &mut context).unwrap();
        assert_eq!(
            material_of(&output).samplers,
            [MaterialSamplerDescriptor {
                name: "Base_Map_sampler".into(),
                state: TextureSampler {
                    wrap_u: expected,
                    wrap_v: expected,
                    mag: FilterMode::Linear,
                    min: FilterMode::Linear,
                    mip: FilterMode::Linear,
                },
            }],
            "{authored}"
        );
    }
}

/// A PBR graph whose output takes the palette constant `constant`, a node
/// kind and its value port, on the input `pin`.
fn lobe_pin_graph(pin: &str, constant: (&str, &str)) -> GraphDocument {
    let source = palette_node(constant.0);
    let value = port_of(&source, constant.1);
    let output = palette_node(Keys::NODE_OUTPUT_PBR);
    let input = port_of(&output, pin);
    let mut graph = GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION);
    graph.edges = vec![value_edge((&source, &value), (&output, &input))];
    graph.nodes = vec![source, output];
    graph
}

#[test]
fn a_pbr_graph_publishes_the_lobe_of_each_fed_lobe_input() {
    let float = (Keys::NODE_CONSTANT_FLOAT, Keys::PORT_OUTPUT);
    let vec2 = (Keys::NODE_CONSTANT_VEC2, Keys::PORT_OUTPUT);
    let vec3 = (Keys::NODE_CONSTANT_VEC3, Keys::PORT_OUTPUT);
    let color = (Keys::NODE_CONSTANT_COLOR, Keys::PORT_OUTPUT);
    let lobe = |set: fn(&mut MaterialPbrLobes)| {
        let mut lobes = MaterialPbrLobes::default();
        set(&mut lobes);
        lobes
    };
    let clearcoat = lobe(|lobes| lobes.clearcoat = true);
    let sheen = lobe(|lobes| lobes.sheen = true);
    let specular = lobe(|lobes| lobes.specular = true);
    let anisotropy = lobe(|lobes| lobes.anisotropy = true);
    let transmission = lobe(|lobes| lobes.transmission = true);
    let cases = [
        (Keys::PORT_PBR_CLEARCOAT_FACTOR, float, clearcoat),
        (Keys::PORT_PBR_CLEARCOAT_ROUGHNESS, float, clearcoat),
        (Keys::PORT_PBR_CLEARCOAT_NORMAL, vec3, clearcoat),
        (Keys::PORT_PBR_SHEEN_COLOR, color, sheen),
        (Keys::PORT_PBR_SHEEN_ROUGHNESS, float, sheen),
        (Keys::PORT_PBR_SPECULAR_FACTOR, float, specular),
        (Keys::PORT_PBR_SPECULAR_COLOR, color, specular),
        (Keys::PORT_PBR_ANISOTROPY_STRENGTH, float, anisotropy),
        (Keys::PORT_PBR_ANISOTROPY_ROTATION, float, anisotropy),
        (Keys::PORT_PBR_ANISOTROPY_DIRECTION, vec2, anisotropy),
        (Keys::PORT_PBR_TRANSMISSION_FACTOR, float, transmission),
        (Keys::PORT_PBR_TRANSMISSION_THICKNESS, float, transmission),
    ];

    let target = GraphTargetProfile::default();
    let mut resolver = AnyAsset;
    for (pin, constant, lobes) in cases {
        let mut context = GraphCompileContext::new(&target, &mut resolver).with_source_asset(AssetId::new());
        let output = ShaderGraphCompiler::new()
            .compile(&lobe_pin_graph(pin, constant), &mut context)
            .unwrap();
        assert_eq!(
            material_of(&output).render,
            MaterialShaderRenderDescriptor::Pbr { lobes },
            "{pin}"
        );
    }
}

#[test]
fn int_uint_and_bool_parameters_publish_sint_uint_and_bool_properties() {
    let (mut count, count_node, count_out) = parameter("Count", Keys::TYPE_INT);
    count.default_value = Some(GraphValue::I64(-4));
    let (mut mask, _, _) = parameter("Mask", Keys::TYPE_UINT);
    mask.default_value = Some(GraphValue::U64(9));
    mask.order = 1;
    let (mut flip, _, _) = parameter("Flip", Keys::TYPE_BOOL);
    flip.default_value = Some(GraphValue::Bool(true));
    flip.order = 2;
    let output = palette_node(Keys::NODE_OUTPUT_UNLIT);
    let alpha = port_of(&output, Keys::PORT_UNLIT_ALPHA);
    let mut graph = GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION);
    graph.edges = vec![value_edge((&count_node, &count_out), (&output, &alpha))];
    graph.nodes = vec![count_node, output];
    graph.variables = vec![count, mask, flip];

    let target = GraphTargetProfile::default();
    let mut resolver = AnyAsset;
    let mut context = GraphCompileContext::new(&target, &mut resolver).with_source_asset(AssetId::new());
    let output = ShaderGraphCompiler::new().compile(&graph, &mut context).unwrap();

    let wgsl = String::from_utf8(output.bytes.clone()).unwrap();
    assert!(wgsl.contains("= material.Count;"), "{wgsl}");
    assert!(!wgsl.contains("@binding"), "the engine declares the inputs: {wgsl}");
    assert_eq!(
        material_of(&output).properties,
        [
            MaterialPropertyDescriptor {
                name: "Count".into(),
                shader_name: Some("Count".into()),
                kind: MaterialPropertyKind::Int,
                default: Some(Value::Int(-4)),
                sampler: None,
                color_space: None,
            },
            MaterialPropertyDescriptor {
                name: "Mask".into(),
                shader_name: Some("Mask".into()),
                kind: MaterialPropertyKind::UInt,
                default: Some(Value::Int(9)),
                sampler: None,
                color_space: None,
            },
            MaterialPropertyDescriptor {
                name: "Flip".into(),
                shader_name: Some("Flip".into()),
                kind: MaterialPropertyKind::Bool,
                default: Some(Value::Bool(true)),
                sampler: None,
                color_space: None,
            },
        ]
    );
}

/// An input of a Shader Subgraph, with no node reading it.
fn subgraph_input(name: &str, data_type: &str, default: GraphValue, order: i32) -> GraphVariable {
    GraphVariable {
        id: VariableId::new(),
        name: name.into(),
        data_type: descriptor(data_type).unwrap(),
        scope: VariableScope::Input,
        default_value: Some(default),
        order,
        extensions: Default::default(),
    }
}

#[test]
fn a_shader_subgraph_publishes_its_interface_and_no_material() {
    let texture = AssetId::new();
    let count = subgraph_input("Count", Keys::TYPE_INT, GraphValue::I64(-2), 0);
    let value = port(Keys::PORT_OUTPUT, Keys::TYPE_INT, PortDirection::Output);
    let mut reader = node(Keys::NODE_SUBGRAPH_INPUT, value.clone());
    reader.properties.insert(
        descriptor(Keys::PROPERTY_VARIABLE).unwrap().key,
        GraphValue::Variable(count.id),
    );
    let out = port(
        &format!("{}.Out", Keys::PORT_SUBGRAPH_OUTPUT_PREFIX),
        Keys::TYPE_FLOAT,
        PortDirection::Input,
    );
    let output = node(Keys::NODE_OUTPUT_SUBGRAPH, out.clone());
    let mut graph = GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION);
    graph.edges = vec![value_edge((&reader, &value), (&output, &out))];
    graph.nodes = vec![reader, output];
    let uv0 = GraphValue::Enum(descriptor(Keys::DEFAULT_UV0).unwrap().key);
    let map = GraphValue::Asset(acacia_graph::GraphAssetValue {
        asset: texture,
        expected: None,
    });
    graph.variables = vec![
        count,
        subgraph_input("UV", Keys::TYPE_VEC2, uv0, 1),
        subgraph_input("Map", Keys::TYPE_TEXTURE_2D, map, 2),
    ];

    let target = GraphTargetProfile::default();
    let mut resolver = AnyAsset;
    let mut context = GraphCompileContext::new(&target, &mut resolver).with_source_asset(AssetId::new());
    let output = ShaderGraphCompiler::new().compile(&graph, &mut context).unwrap();

    assert_eq!(output.type_name, "acacia.material.shadersubgraph");
    assert!(output.auxiliary_outputs.is_empty());
    let decoded = ShaderSubgraph::decode(&output.bytes).unwrap();
    let value = acacia_binary::binary_value::decode(&output.bytes).unwrap();
    assert_eq!(value.get("schema").and_then(acacia_binary::Value::as_integer), Some(0));
    let port = |name: &str, value_type, default| ShaderSubgraphPortDescriptor {
        name: name.into(),
        value_type,
        default,
    };
    assert_eq!(
        decoded,
        ShaderSubgraph {
            schema: SHADER_SUBGRAPH_SCHEMA,
            inputs: vec![
                port(
                    "Count",
                    ShaderSubgraphValueType::Int,
                    Some(ShaderSubgraphPortDefault::Int { value: -2 }),
                ),
                port(
                    "UV",
                    ShaderSubgraphValueType::Vec2,
                    Some(ShaderSubgraphPortDefault::VertexUV0),
                ),
                port(
                    "Map",
                    ShaderSubgraphValueType::Texture2D,
                    Some(ShaderSubgraphPortDefault::Texture2D {
                        texture: AssetRef::new(texture),
                    }),
                ),
            ],
            outputs: vec![port("Out", ShaderSubgraphValueType::Float, None)],
        }
    );
}

#[test]
fn shader_subgraph_decode_rejects_unsupported_schema_versions() {
    let future = ShaderSubgraph {
        schema: SHADER_SUBGRAPH_SCHEMA + 1,
        ..ShaderSubgraph::default()
    };
    let bytes = encode(&future).unwrap();
    assert!(matches!(
        ShaderSubgraph::decode(&bytes),
        Err(ShaderSubgraphDecodeError::UnsupportedSchema {
            version: 1,
            expected: 0
        })
    ));
    let uv0 = acacia_binary::to_value(&ShaderSubgraphPortDefault::VertexUV0).unwrap();
    assert_eq!(
        uv0.get("kind").and_then(acacia_binary::Value::as_str),
        Some("vertex_uv0")
    );
}
