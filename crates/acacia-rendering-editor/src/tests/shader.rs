use acacia_core::{AssetId, DiagnosticSeverity, PortCapacity, PortDirection};
use acacia_editor_rs::EditorPluginSession;
use acacia_graph::{
    ConnectionDecision, ConnectionEnd, EdgeId, GraphAssetValue, GraphDiagnostics, GraphDocument, GraphEdge,
    GraphElementId, GraphEndpoint, GraphId, GraphNode, GraphSchema, GraphSchemaProvider, GraphValue, descriptor,
};
use acacia_script_host::{editor::EDITOR_DECLARATIONS, editor::EditorDeclarationKind, editor::EditorGraphSchema};
use acacia_shader::{SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphDescriptorKeys as Keys, shader_graph_domain};

use crate::ShaderGraphSchema;
use crate::shader::{PBR_TEMPLATE, SUBGRAPH_TEMPLATE, UNLIT_TEMPLATE};

fn schema() -> GraphSchema {
    ShaderGraphSchema.schema()
}

fn node(key: &str) -> GraphNode {
    schema()
        .node_kind(&descriptor(key).unwrap().key)
        .unwrap()
        .instantiate([0.0, 0.0], None)
        .unwrap()
}

fn diagnostics(graph: &GraphDocument) -> GraphDiagnostics {
    let mut diagnostics = GraphDiagnostics::new();
    ShaderGraphSchema.validate(graph, &mut diagnostics);
    diagnostics
}

fn decide(output: &GraphNode, from: usize, input: &GraphNode, to: usize) -> ConnectionDecision {
    ShaderGraphSchema.connection_policy(
        &GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION),
        ConnectionEnd {
            node: output,
            port: &output.ports[from],
        },
        ConnectionEnd {
            node: input,
            port: &input.ports[to],
        },
    )
}

#[test]
fn the_package_editor_declares_the_shader_graph_domain() {
    assert!(EDITOR_DECLARATIONS.iter().any(|entry| {
        entry.plugin == "acacia_rendering_editor"
            && entry.kind
                == EditorDeclarationKind::GraphSchema(EditorGraphSchema {
                    domain: "acacia.shader",
                })
    }));
    let session = EditorPluginSession::new(|_, _| Err("no host".into()));

    let reply = session.call("graphSchemas", &serde_json::Value::Null).unwrap();

    assert_eq!(reply["failures"], serde_json::json!([]));
    let schemas: Vec<GraphSchema> = serde_json::from_value(reply["schemas"].clone()).unwrap();
    // Domain features declare their schemas beside this one.
    assert_eq!(
        schemas
            .iter()
            .filter(|schema| schema.domain == shader_graph_domain())
            .count(),
        1
    );
}

#[test]
fn the_schema_is_valid_and_offers_every_palette_node() {
    let schema = schema();
    schema.validate().unwrap();
    assert!(schema.capabilities.contains(
        acacia_graph::GraphCapabilities::VARIABLES
            | acacia_graph::GraphCapabilities::GROUPS
            | acacia_graph::GraphCapabilities::NOTES
    ));

    let titles: Vec<_> = schema
        .nodes
        .iter()
        .map(|node| (node.category.as_str(), node.title.as_str()))
        .collect();
    assert_eq!(
        titles,
        [
            ("Constants", "Float"),
            ("Constants", "Vector 2"),
            ("Constants", "Vector 3"),
            ("Constants", "Vector 4"),
            ("Constants", "Color"),
            ("Math", "Add"),
            ("Math", "Subtract"),
            ("Math", "Multiply"),
            ("Math", "Divide"),
            ("Math", "Power"),
            ("Math", "Min"),
            ("Math", "Max"),
            ("Math", "Step"),
            ("Math", "ATan2"),
            ("Math", "Sqrt"),
            ("Math", "Abs"),
            ("Math", "Negate"),
            ("Math", "One Minus"),
            ("Math", "Saturate"),
            ("Math", "Sin"),
            ("Math", "Cos"),
            ("Math", "Tan"),
            ("Math", "ASin"),
            ("Math", "ACos"),
            ("Math", "Lerp"),
            ("Math", "Clamp"),
            ("Math", "Smooth Step"),
            ("Logic", "Branch"),
            ("Math", "Remap"),
            ("Vector", "Dot"),
            ("Vector", "Cross"),
            ("Vector", "Normalize"),
            ("Vector", "Length"),
            ("Vector", "Distance"),
            ("Vector", "Reflect"),
            ("Vector", "Refract"),
            ("Channel", "Split"),
            ("Channel", "Combine"),
            ("Channel", "Swizzle"),
            ("Input", "Screen Position"),
            ("Input", "Camera Position"),
            ("Input", "World Position"),
            ("Input", "View Direction"),
            ("Input", "Normal Direction"),
            ("Input", "Vertex UV"),
            ("Input", "Vertex Color"),
            ("Input", "Parameter"),
            ("UV", "Tiling and Offset"),
            ("UV", "Rotate"),
            ("UV", "Polar Coordinates"),
            ("UV", "Spherize"),
            ("UV", "Flipbook"),
            ("Noise", "Perlin Noise"),
            ("Noise", "Checkerboard"),
            ("Noise", "Simplex Noise"),
            ("Noise", "Value Noise"),
            ("Noise", "Voronoi Noise"),
            ("Shape", "Circle"),
            ("Shape", "Rectangle"),
            ("Shape", "Rounded Rectangle"),
            ("Shape", "Polygon"),
            ("Color", "Color Space Conversion"),
            ("Texture", "Sample Texture 2D"),
            ("Texture", "Sample Texture 2D LOD"),
            ("Texture", "Sample Texture 2D Gradient"),
            ("Texture", "Sample Texture 2D Bias"),
            ("Texture", "Sample Ramp"),
            ("Texture", "Texture Size"),
            ("Normal", "Normal Unpack"),
            ("Normal", "Normal Strength"),
            ("Normal", "Normal Blend"),
            ("Normal", "Tangent to World"),
            ("Custom", "Custom Function"),
            ("Subgraph", "Subgraph Input"),
            ("Subgraph", "Subgraph"),
            ("Output", "Unlit Output"),
            ("Output", "PBR Output"),
            ("Output", "Subgraph Output"),
        ]
    );
    let variable_type_keys: Vec<_> = schema
        .variable_types
        .iter()
        .map(|entry| entry.data_type.key.as_str())
        .collect();
    assert_eq!(
        variable_type_keys,
        [
            Keys::TYPE_FLOAT,
            Keys::TYPE_VEC2,
            Keys::TYPE_VEC3,
            Keys::TYPE_VEC4,
            Keys::TYPE_COLOR,
            Keys::TYPE_INT,
            Keys::TYPE_UINT,
            Keys::TYPE_BOOL,
            Keys::TYPE_TEXTURE_2D,
        ]
    );
    for property_type in [
        Keys::TYPE_COLOR_SPACE_MODE,
        Keys::TYPE_SWIZZLE_MASK,
        Keys::TYPE_WGSL,
        Keys::TYPE_VARIABLE,
        Keys::TYPE_SHADER_SUBGRAPH,
    ] {
        assert!(
            schema
                .types
                .iter()
                .any(|entry| entry.reference.key.as_str() == property_type),
            "missing declared property type {property_type}"
        );
    }
    let color_space = schema
        .node_kind(&descriptor(Keys::NODE_COLOR_SPACE_CONVERSION).unwrap().key)
        .unwrap();
    let mode_choices: Vec<_> = color_space.properties[0]
        .choices
        .iter()
        .map(|choice| choice.value.key.as_str())
        .collect();
    assert_eq!(
        mode_choices,
        [
            Keys::COLOR_SPACE_SRGB_TO_LINEAR,
            Keys::COLOR_SPACE_LINEAR_TO_SRGB,
            Keys::COLOR_SPACE_RGB_TO_HSV,
            Keys::COLOR_SPACE_HSV_TO_RGB,
        ]
    );
    assert_eq!(
        color_space.properties[0].default_value,
        Some(GraphValue::Enum(
            descriptor(Keys::COLOR_SPACE_SRGB_TO_LINEAR).unwrap().key
        ))
    );
    let subgraph_spec = schema
        .subgraph_spec(&descriptor(Keys::NODE_SUBGRAPH).unwrap().key)
        .unwrap();
    assert_eq!(subgraph_spec.asset_property.key.as_str(), Keys::PROPERTY_SUBGRAPH);
    assert_eq!(
        schema
            .edge_kind_for(&descriptor(Keys::TYPE_TEXTURE_2D).unwrap())
            .unwrap()
            .reference
            .key
            .as_str(),
        Keys::EDGE_VALUE
    );
}

#[test]
fn the_templates_compile_cleanly() {
    let schema = schema();
    for key in [UNLIT_TEMPLATE, PBR_TEMPLATE, SUBGRAPH_TEMPLATE] {
        let template = schema.template(&descriptor(key).unwrap().key).unwrap();
        let document = template.instantiate("ShaderGraph");

        assert_ne!(document.id, template.document.id, "{key}");
        assert!(
            !diagnostics(&document).has_errors(),
            "{key}: {:?}",
            diagnostics(&document)
        );
    }
}

#[test]
fn every_node_kind_makes_ports_the_compiler_accepts() {
    let mut graph = GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION);
    graph.nodes = schema()
        .nodes
        .iter()
        .filter(|kind| {
            !matches!(
                kind.reference.key.as_str(),
                Keys::NODE_OUTPUT_SUBGRAPH | Keys::NODE_SUBGRAPH_INPUT
            )
        })
        .map(|kind| kind.instantiate([0.0, 0.0], None).unwrap())
        .collect();

    let port_errors: Vec<_> = diagnostics(&graph)
        .iter()
        .filter(|diagnostic| diagnostic.code.starts_with("shader.port"))
        .cloned()
        .collect();
    assert!(port_errors.is_empty(), "{port_errors:?}");
}

#[test]
fn subgraph_descriptor_exposes_subgraph_ports_and_ignores_material_graphs() {
    let schema = schema();
    let unlit = schema
        .template(&descriptor(UNLIT_TEMPLATE).unwrap().key)
        .unwrap()
        .instantiate("Unlit");
    assert!(ShaderGraphSchema.subgraph_descriptor(&unlit).is_none());

    let mut subgraph = schema
        .template(&descriptor(SUBGRAPH_TEMPLATE).unwrap().key)
        .unwrap()
        .instantiate("Subgraph");
    let texture = AssetId::new();
    subgraph.variables.push(acacia_graph::GraphVariable {
        id: acacia_graph::VariableId::new(),
        name: "UV".to_string(),
        data_type: descriptor(Keys::TYPE_VEC2).unwrap(),
        scope: acacia_core::VariableScope::Input,
        default_value: Some(GraphValue::Enum(descriptor(Keys::DEFAULT_UV0).unwrap().key)),
        order: 1,
        extensions: Default::default(),
    });
    subgraph.variables.push(acacia_graph::GraphVariable {
        id: acacia_graph::VariableId::new(),
        name: "Map".to_string(),
        data_type: descriptor(Keys::TYPE_TEXTURE_2D).unwrap(),
        scope: acacia_core::VariableScope::Input,
        default_value: Some(GraphValue::Asset(GraphAssetValue {
            asset: texture,
            expected: Some(descriptor(Keys::TYPE_TEXTURE_2D).unwrap()),
        })),
        order: 2,
        extensions: Default::default(),
    });
    subgraph.variables.push(acacia_graph::GraphVariable {
        id: acacia_graph::VariableId::new(),
        name: "UnsetMap".to_string(),
        data_type: descriptor(Keys::TYPE_TEXTURE_2D).unwrap(),
        scope: acacia_core::VariableScope::Input,
        default_value: Some(GraphValue::Asset(GraphAssetValue {
            asset: AssetId::NIL,
            expected: Some(descriptor(Keys::TYPE_TEXTURE_2D).unwrap()),
        })),
        order: 3,
        extensions: Default::default(),
    });

    let described = ShaderGraphSchema.subgraph_descriptor(&subgraph).unwrap();
    assert_eq!(described.title, "Shader Subgraph");
    assert_eq!(described.category, "Subgraph");
    let summary: Vec<_> = described
        .ports
        .iter()
        .map(|port| {
            (
                port.direction,
                port.name.as_str(),
                port.data_type.key.as_str(),
                port.default_value.clone(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (PortDirection::Input, "In", Keys::TYPE_FLOAT, Some(GraphValue::F64(0.0)),),
            (
                PortDirection::Input,
                "UV",
                Keys::TYPE_VEC2,
                Some(GraphValue::Enum(descriptor(Keys::DEFAULT_UV0).unwrap().key)),
            ),
            (
                PortDirection::Input,
                "Map",
                Keys::TYPE_TEXTURE_2D,
                Some(GraphValue::Asset(GraphAssetValue {
                    asset: texture,
                    expected: Some(descriptor(Keys::TYPE_TEXTURE_2D).unwrap()),
                })),
            ),
            (PortDirection::Input, "UnsetMap", Keys::TYPE_TEXTURE_2D, None),
            (PortDirection::Output, "Out", Keys::TYPE_FLOAT, None),
        ]
    );
}

#[test]
fn validation_reports_what_the_compiler_refuses() {
    let mut graph = GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION);
    graph.nodes.push(node(Keys::NODE_CONSTANT_FLOAT));

    let reported = diagnostics(&graph);

    assert!(
        reported
            .iter()
            .any(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error),
        "{reported:?}"
    );
}

/// A node of kind `kind` whose one port is `definition`, of type `ty`.
fn one_port_node(kind: &str, definition: &str, ty: &str, direction: PortDirection) -> GraphNode {
    let mut node = node(Keys::NODE_CONSTANT_FLOAT);
    node.kind = descriptor(kind).unwrap();
    node.properties.clear();
    let port = &mut node.ports[0];
    port.definition = descriptor(definition).unwrap();
    port.data_type = descriptor(ty).unwrap();
    port.direction = direction;
    port.capacity = match direction {
        PortDirection::Input => PortCapacity::Single,
        PortDirection::Output => PortCapacity::Multi,
    };
    node
}

fn connect(graph: &mut GraphDocument, from: &GraphNode, to: &GraphNode, to_port: &str) {
    let port = |node: &GraphNode, key: &str| {
        node.ports
            .iter()
            .find(|port| port.definition.key.as_str() == key)
            .unwrap()
            .id
    };
    graph.edges.push(GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_VALUE).unwrap(),
        from: GraphEndpoint {
            node: from.id,
            port: Some(from.ports[0].id),
        },
        to: GraphEndpoint {
            node: to.id,
            port: Some(port(to, to_port)),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    });
}

#[test]
fn a_subgraph_validates_as_its_import_checks_it() {
    let out = format!("{}.Out", Keys::PORT_SUBGRAPH_OUTPUT_PREFIX);
    let constant = node(Keys::NODE_CONSTANT_FLOAT);
    let output = one_port_node(Keys::NODE_OUTPUT_SUBGRAPH, &out, Keys::TYPE_FLOAT, PortDirection::Input);
    let mut graph = GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION);
    connect(&mut graph, &constant, &output, &out);
    graph.nodes = vec![constant, output];
    assert!(!diagnostics(&graph).has_errors(), "{:?}", diagnostics(&graph));

    let property = parameter(Keys::TYPE_FLOAT);
    graph.nodes.push(property.clone());
    let reported = diagnostics(&graph);
    assert!(
        reported.iter().any(|diagnostic| {
            diagnostic.code == "shader.subgraph_property"
                && diagnostic.element == Some(GraphElementId::Node(property.id))
        }),
        "{reported:?}"
    );
}

#[test]
fn a_subgraph_node_reports_that_validation_reads_no_subgraph() {
    let mut subgraph = one_port_node(
        Keys::NODE_SUBGRAPH,
        &format!("{}.Out", Keys::PORT_SUBGRAPH_OUTPUT_PREFIX),
        Keys::TYPE_FLOAT,
        PortDirection::Output,
    );
    subgraph.properties.insert(
        descriptor(Keys::PROPERTY_SUBGRAPH).unwrap().key,
        GraphValue::Asset(GraphAssetValue {
            asset: AssetId::new(),
            expected: None,
        }),
    );
    let unlit = node(Keys::NODE_OUTPUT_UNLIT);
    let mut graph = GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION);
    connect(&mut graph, &subgraph, &unlit, Keys::PORT_UNLIT_ALPHA);
    graph.nodes = vec![subgraph.clone(), unlit];

    let reported = diagnostics(&graph);

    assert!(
        reported.iter().any(|diagnostic| {
            diagnostic.code == "shader.subgraph_unresolved"
                && diagnostic.element == Some(GraphElementId::Node(subgraph.id))
        }),
        "{reported:?}"
    );
}

#[test]
fn arithmetic_takes_any_numeric_type_and_other_ports_their_own() {
    let vec3 = node(Keys::NODE_CONSTANT_VEC3);
    let texture = node(Keys::NODE_SAMPLE_TEXTURE_2D);
    let add = node(Keys::NODE_ADD);
    let unlit = node(Keys::NODE_OUTPUT_UNLIT);
    let uv = node(Keys::NODE_VERTEX_UV);

    assert_eq!(decide(&vec3, 0, &add, 0), ConnectionDecision::Allowed);
    assert_eq!(decide(&add, 2, &unlit, 0), ConnectionDecision::Allowed);
    assert_eq!(decide(&uv, 0, &texture, 1), ConnectionDecision::Allowed);
    for (output, from, input, to) in [(&uv, 0, &unlit, 1), (&vec3, 0, &unlit, 0)] {
        assert!(matches!(
            decide(output, from, input, to),
            ConnectionDecision::Rejected { .. }
        ));
    }
    let mut sampler = node(Keys::NODE_SAMPLE_TEXTURE_2D);
    sampler.ports[2].data_type = descriptor(Keys::TYPE_TEXTURE_2D).unwrap();
    assert!(matches!(
        decide(&sampler, 2, &add, 1),
        ConnectionDecision::Rejected { .. }
    ));
}

#[test]
fn lerp_accepts_vectors_and_colors_in_both_directions() {
    let lerp = node(Keys::NODE_LERP);
    let pbr = node(Keys::NODE_OUTPUT_PBR);
    for kind in [Keys::NODE_CONSTANT_VEC3, Keys::NODE_CONSTANT_COLOR] {
        let source = node(kind);
        for input in [0, 1] {
            assert_eq!(decide(&source, 0, &lerp, input), ConnectionDecision::Allowed);
        }
    }
    for input in [0, 1] {
        assert_eq!(decide(&lerp, 3, &pbr, input), ConnectionDecision::Allowed);
    }
}

#[test]
fn every_polymorphic_port_accepts_numeric_values_and_refuses_resources() {
    let pbr = node(Keys::NODE_OUTPUT_PBR);
    let numeric_sources: Vec<_> = [
        Keys::NODE_CONSTANT_FLOAT,
        Keys::NODE_CONSTANT_VEC2,
        Keys::NODE_CONSTANT_VEC3,
        Keys::NODE_CONSTANT_VEC4,
        Keys::NODE_CONSTANT_COLOR,
    ]
    .into_iter()
    .map(node)
    .collect();
    for definition in schema()
        .nodes
        .into_iter()
        .filter(|kind| acacia_shader::shader_graph_node_is_polymorphic(kind.reference.key.as_str()))
    {
        let candidate = definition.instantiate([0.0, 0.0], None).unwrap();
        for (index, port) in candidate.ports.iter().enumerate() {
            if !acacia_shader::shader_graph_port_is_polymorphic(
                candidate.kind.key.as_str(),
                port.definition.key.as_str(),
            ) {
                continue;
            }
            if port.direction == acacia_core::PortDirection::Output {
                for target in [0, 1, 2] {
                    assert_eq!(
                        decide(&candidate, index, &pbr, target),
                        ConnectionDecision::Allowed,
                        "{}",
                        candidate.kind.key
                    );
                }
                let texture = node(Keys::NODE_SAMPLE_TEXTURE_2D);
                assert!(matches!(
                    decide(&candidate, index, &texture, 0),
                    ConnectionDecision::Rejected { .. }
                ));
                continue;
            }
            for source in &numeric_sources {
                assert_eq!(
                    decide(source, 0, &candidate, index),
                    ConnectionDecision::Allowed,
                    "{}",
                    candidate.kind.key
                );
            }
            for ty in [Keys::TYPE_TEXTURE_2D, "acacia.shader.type.sampler"] {
                let mut resource = node(Keys::NODE_SAMPLE_TEXTURE_2D);
                resource.ports[2].data_type = descriptor(ty).unwrap();
                assert!(matches!(
                    decide(&resource, 2, &candidate, index),
                    ConnectionDecision::Rejected { .. }
                ));
                let mut invalid = candidate.clone();
                invalid.ports[index].data_type = descriptor(ty).unwrap();
                assert!(matches!(
                    decide(&resource, 2, &invalid, index),
                    ConnectionDecision::Rejected { .. }
                ));
            }
        }
    }
}

/// A parameter node reading a variable of type `ty`.
fn parameter(ty: &str) -> GraphNode {
    let mut parameter = node(Keys::NODE_CONSTANT_FLOAT);
    parameter.kind = descriptor(Keys::NODE_PARAMETER).unwrap();
    parameter.ports[0].definition = descriptor(Keys::PORT_OUTPUT).unwrap();
    parameter.ports[0].data_type = descriptor(ty).unwrap();
    parameter
}

#[test]
fn the_branch_predicate_takes_only_a_bool() {
    let branch = node(Keys::NODE_BRANCH);
    let flag = parameter(Keys::TYPE_BOOL);
    assert_eq!(decide(&flag, 0, &branch, 0), ConnectionDecision::Allowed);
    for source in [
        node(Keys::NODE_CONSTANT_FLOAT),
        node(Keys::NODE_CONSTANT_COLOR),
        parameter(Keys::TYPE_INT),
        parameter(Keys::TYPE_UINT),
    ] {
        assert!(
            matches!(decide(&source, 0, &branch, 0), ConnectionDecision::Rejected { .. }),
            "{}",
            source.ports[0].data_type.key
        );
    }
    let upstream = node(Keys::NODE_BRANCH);
    assert!(matches!(
        decide(&upstream, 3, &branch, 0),
        ConnectionDecision::Rejected { .. }
    ));
    for input in [1, 2] {
        assert!(matches!(
            decide(&flag, 0, &branch, input),
            ConnectionDecision::Rejected { .. }
        ));
        assert_eq!(
            decide(&node(Keys::NODE_CONSTANT_COLOR), 0, &branch, input),
            ConnectionDecision::Allowed
        );
    }
}

#[test]
fn float_inputs_take_integers_and_bools_but_polymorphic_ports_do_not() {
    let unlit = node(Keys::NODE_OUTPUT_UNLIT);
    let combine = node(Keys::NODE_COMBINE);
    let add = node(Keys::NODE_ADD);
    for ty in [Keys::TYPE_INT, Keys::TYPE_UINT, Keys::TYPE_BOOL] {
        let source = parameter(ty);
        assert_eq!(decide(&source, 0, &unlit, 1), ConnectionDecision::Allowed);
        assert_eq!(decide(&source, 0, &combine, 0), ConnectionDecision::Allowed);
        for (input, to) in [(&unlit, 0), (&add, 0)] {
            assert!(
                matches!(decide(&source, 0, input, to), ConnectionDecision::Rejected { .. }),
                "{ty} into {}",
                input.kind.key
            );
        }
    }
}

#[test]
fn cross_ports_are_exact_vec3_and_channels_accept_colors() {
    let cross = node(Keys::NODE_CROSS);
    for key in [
        Keys::NODE_CONSTANT_FLOAT,
        Keys::NODE_CONSTANT_VEC2,
        Keys::NODE_CONSTANT_VEC3,
        Keys::NODE_CONSTANT_VEC4,
        Keys::NODE_CONSTANT_COLOR,
    ] {
        let source = node(key);
        for input in [0, 1] {
            let decision = decide(&source, 0, &cross, input);
            if key == Keys::NODE_CONSTANT_VEC3 {
                assert_eq!(decision, ConnectionDecision::Allowed);
            } else {
                assert!(matches!(decision, ConnectionDecision::Rejected { .. }));
            }
        }
    }
    let color = node(Keys::NODE_CONSTANT_COLOR);
    let sample = node(Keys::NODE_SAMPLE_TEXTURE_2D);
    for key in [Keys::NODE_SPLIT, Keys::NODE_SWIZZLE] {
        let channel = node(key);
        assert_eq!(decide(&color, 0, &channel, 0), ConnectionDecision::Allowed);
        assert_eq!(decide(&sample, 2, &channel, 0), ConnectionDecision::Allowed);
    }
}

#[test]
fn geometry_outputs_connect_to_matching_pbr_and_color_inputs() {
    let pbr = node(Keys::NODE_OUTPUT_PBR);
    for key in [
        Keys::NODE_CAMERA_POSITION,
        Keys::NODE_WORLD_POSITION,
        Keys::NODE_VIEW_DIRECTION,
        Keys::NODE_NORMAL_DIRECTION,
    ] {
        let source = node(key);
        assert_eq!(decide(&source, 0, &pbr, 1), ConnectionDecision::Allowed);
    }
    let color = node(Keys::NODE_VERTEX_COLOR);
    let unlit = node(Keys::NODE_OUTPUT_UNLIT);
    assert_eq!(decide(&color, 0, &pbr, 0), ConnectionDecision::Allowed);
    assert_eq!(decide(&color, 0, &unlit, 0), ConnectionDecision::Allowed);
}

#[test]
fn custom_function_ports_follow_their_declared_types() {
    assert!(
        schema()
            .capabilities
            .contains(acacia_graph::GraphCapabilities::DYNAMIC_PORTS)
    );
    let mut custom = node(Keys::NODE_CUSTOM_FUNCTION);
    custom.ports[0].data_type = descriptor(Keys::TYPE_VEC3).unwrap();
    custom.ports[1].data_type = descriptor(Keys::TYPE_COLOR).unwrap();
    let vector = node(Keys::NODE_CONSTANT_VEC3);
    let color = node(Keys::NODE_CONSTANT_COLOR);
    let pbr = node(Keys::NODE_OUTPUT_PBR);
    assert_eq!(decide(&vector, 0, &custom, 0), ConnectionDecision::Allowed);
    assert!(matches!(
        decide(&color, 0, &custom, 0),
        ConnectionDecision::Rejected { .. }
    ));
    assert_eq!(decide(&custom, 1, &pbr, 0), ConnectionDecision::Allowed);
}
