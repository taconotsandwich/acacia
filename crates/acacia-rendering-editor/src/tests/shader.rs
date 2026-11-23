use acacia_core::DiagnosticSeverity;
use acacia_editor_rs::EditorPluginSession;
use acacia_graph::{
    ConnectionDecision, ConnectionEnd, GraphDiagnostics, GraphDocument, GraphId, GraphNode, GraphSchema,
    GraphSchemaProvider, descriptor,
};
use acacia_script_host::{editor::EDITOR_DECLARATIONS, editor::EditorDeclarationKind, editor::EditorGraphSchema};
use acacia_shader::{ShaderGraphDescriptorKeys as Keys, shader_graph_domain};

use crate::ShaderGraphSchema;
use crate::shader::UNLIT_TEMPLATE;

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
        &GraphDocument::new(GraphId::new(), shader_graph_domain(), 1),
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
            ("Math", "Remap"),
            ("Math", "Refract"),
            ("Input", "Vertex UV"),
            ("UV", "Polar Coordinates"),
            ("UV", "Spherize"),
            ("UV", "Flipbook"),
            ("Noise", "Simplex Noise"),
            ("Noise", "Value Noise"),
            ("Noise", "Voronoi Noise"),
            ("Shape", "Circle"),
            ("Shape", "Rectangle"),
            ("Shape", "Rounded Rectangle"),
            ("Shape", "Polygon"),
            ("Color", "Color Space Conversion"),
            ("Texture", "Sample Texture 2D"),
            ("Texture", "Gradient"),
            ("Texture", "Texture Size"),
            ("Output", "Unlit Output"),
            ("Output", "PBR Output"),
        ]
    );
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
fn the_template_compiles_to_a_shader() {
    let schema = schema();
    let template = schema.template(&descriptor(UNLIT_TEMPLATE).unwrap().key).unwrap();
    let document = template.instantiate("ShaderGraph");

    assert_ne!(document.id, template.document.id);
    assert!(!diagnostics(&document).has_errors(), "{:?}", diagnostics(&document));
}

#[test]
fn every_node_kind_makes_ports_the_compiler_accepts() {
    let mut graph = GraphDocument::new(GraphId::new(), shader_graph_domain(), 1);
    graph.nodes = schema()
        .nodes
        .iter()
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
fn validation_reports_what_the_compiler_refuses() {
    let mut graph = GraphDocument::new(GraphId::new(), shader_graph_domain(), 1);
    graph.nodes.push(node(Keys::NODE_CONSTANT_FLOAT));

    let reported = diagnostics(&graph);

    assert!(
        reported
            .iter()
            .any(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error),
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
