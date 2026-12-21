//! The Shader Graph domain: its value types, its one edge kind, the nodes the
//! compiler lowers and the unlit graph a new asset starts as. Connections
//! and diagnostics follow the domain's own compiler.

use acacia_core::AssetId;
use acacia_core::{PortCapacity, PortDirection};
use acacia_editor_rs::graph_schema;
use acacia_graph::{
    ConnectionDecision, ConnectionEnd, DescriptorRef, DynamicPortPolicy, EdgeKindDescriptor, GraphAssetResolveError,
    GraphAssetResolver, GraphCapabilities, GraphCompileContext, GraphCompiler, GraphDiagnostic, GraphDiagnostics,
    GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphSchema, GraphSchemaProvider, GraphTargetProfile,
    GraphTemplate, GraphTypeDescriptor, GraphValue, NodeCapabilities, NodeKindDescriptor, PortDescriptor, PortFlags,
    PortOrientation, PropertyDescriptor, descriptor, exact_type_connection, refuse_self_connection,
};
use acacia_shader::{
    SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphCompiler, ShaderGraphDescriptorKeys as Keys, shader_graph_domain,
};

/// The key of the template a new Shader Graph asset starts as.
pub const UNLIT_TEMPLATE: &str = "acacia.shader.template.unlit";

/// The types an arithmetic port takes, as the compiler's numeric
/// expectation lists them.
const NUMERIC_TYPES: [&str; 5] = [
    Keys::TYPE_FLOAT,
    Keys::TYPE_VEC2,
    Keys::TYPE_VEC3,
    Keys::TYPE_VEC4,
    Keys::TYPE_COLOR,
];

#[derive(Default)]
pub struct ShaderGraphSchema;

#[graph_schema("acacia.shader")]
impl GraphSchemaProvider for ShaderGraphSchema {
    fn schema(&self) -> GraphSchema {
        GraphSchema {
            settings: Vec::new(),
            variable_types: Vec::new(),
            point_surfaces: Vec::new(),
            node_previews: Vec::new(),
            subgraphs: Vec::new(),
            domain: shader_graph_domain(),
            version: SHADER_GRAPH_DOMAIN_VERSION,
            capabilities: GraphCapabilities::VARIABLES | GraphCapabilities::GROUPS | GraphCapabilities::NOTES,
            types: [
                (Keys::TYPE_FLOAT, "Float"),
                (Keys::TYPE_VEC2, "Vector 2"),
                (Keys::TYPE_VEC3, "Vector 3"),
                (Keys::TYPE_VEC4, "Vector 4"),
                (Keys::TYPE_COLOR, "Color"),
                (Keys::TYPE_TEXTURE_2D, "Texture 2D"),
            ]
            .into_iter()
            .map(|(key, name)| GraphTypeDescriptor {
                variable_type: None,
                reference: key_ref(key),
                display_name: name.to_string(),
                color: None,
            })
            .collect(),
            edges: vec![EdgeKindDescriptor {
                reference: key_ref(Keys::EDGE_VALUE),
                display_name: "Value".to_string(),
                properties: Vec::new(),
                port_types: Vec::new(),
            }],
            nodes: node_kinds(),
            templates: vec![unlit_template()],
        }
    }

    /// What the compiler would report, so the editor shows it on the nodes
    /// and ports before the asset imports.
    fn validate(&self, graph: &GraphDocument, out: &mut GraphDiagnostics) {
        let target = GraphTargetProfile::default();
        let mut resolver = AnyAsset;
        let mut context = GraphCompileContext::new(&target, &mut resolver);
        match ShaderGraphCompiler::new().compile(graph, &mut context) {
            Ok(_) => out.extend(context.finish().1),
            Err(failure) if failure.diagnostics.is_empty() => {
                out.push(GraphDiagnostic::error("shader.compile", failure.message));
            }
            Err(failure) => out.extend(failure.diagnostics),
        }
    }

    /// Arithmetic takes any numeric type, as the compiler does; every other
    /// port takes its own type.
    fn connection_policy(
        &self,
        _graph: &GraphDocument,
        output: ConnectionEnd<'_>,
        input: ConnectionEnd<'_>,
    ) -> ConnectionDecision {
        if let Some(refused) = refuse_self_connection(output, input) {
            return refused;
        }
        let numeric = |end: ConnectionEnd<'_>| NUMERIC_TYPES.contains(&end.port.data_type.key.as_str());
        let arithmetic_input = matches!(
            input.port.definition.key.as_str(),
            Keys::PORT_ARITHMETIC_A | Keys::PORT_ARITHMETIC_B
        );
        let arithmetic_output = output.port.definition.key.as_str() == Keys::PORT_ARITHMETIC_RESULT;
        if (arithmetic_input || arithmetic_output) && numeric(output) && numeric(input) {
            ConnectionDecision::Allowed
        } else {
            exact_type_connection(output, input)
        }
    }
}

/// Validation never loads assets; it takes every reference as it stands.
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

fn key_ref(key: &str) -> DescriptorRef {
    descriptor(key).expect("Shader Graph descriptor keys are valid")
}

fn port(key: &str, name: &str, direction: PortDirection, data_type: &str) -> PortDescriptor {
    PortDescriptor {
        reference: key_ref(key),
        display_name: name.to_string(),
        direction,
        data_type: key_ref(data_type),
        capacity: match direction {
            PortDirection::Input => PortCapacity::Single,
            PortDirection::Output => PortCapacity::Multi,
        },
        order: 0,
        orientation: PortOrientation::Horizontal,
        default_value: None,
        flags: PortFlags::empty(),
    }
}

fn input(key: &str, name: &str, data_type: &str) -> PortDescriptor {
    port(key, name, PortDirection::Input, data_type)
}

fn output(key: &str, name: &str, data_type: &str) -> PortDescriptor {
    port(key, name, PortDirection::Output, data_type)
}

fn node_kind(
    key: &str,
    title: &str,
    category: &str,
    ports: Vec<PortDescriptor>,
    properties: Vec<PropertyDescriptor>,
) -> NodeKindDescriptor {
    NodeKindDescriptor {
        reference: key_ref(key),
        version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
        title: title.to_string(),
        category: category.to_string(),
        icon: None,
        search_terms: Vec::new(),
        documentation: None,
        ports: ports
            .into_iter()
            .zip(0..)
            .map(|(port, order)| PortDescriptor { order, ..port })
            .collect(),
        properties,
        capabilities: NodeCapabilities::SELECTABLE
            | NodeCapabilities::MOVABLE
            | NodeCapabilities::DELETABLE
            | NodeCapabilities::COPYABLE
            | NodeCapabilities::DUPLICABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    }
}

/// A constant: one output of its type and the value it holds.
fn constant(key: &str, title: &str, port_key: &str, data_type: &str, value: GraphValue) -> NodeKindDescriptor {
    node_kind(
        key,
        title,
        "Constants",
        vec![output(port_key, "Value", data_type)],
        vec![PropertyDescriptor {
            reference: key_ref(Keys::PROPERTY_VALUE),
            display_name: "Value".to_string(),
            value_type: key_ref(data_type),
            default_value: Some(value),
            required: true,
            choices: Vec::new(),
            blank: None,
            element: None,
            choice_source: None,
        }],
    )
}

fn arithmetic(key: &str, title: &str) -> NodeKindDescriptor {
    node_kind(
        key,
        title,
        "Math",
        vec![
            input(Keys::PORT_ARITHMETIC_A, "A", Keys::TYPE_FLOAT),
            input(Keys::PORT_ARITHMETIC_B, "B", Keys::TYPE_FLOAT),
            output(Keys::PORT_ARITHMETIC_RESULT, "Result", Keys::TYPE_FLOAT),
        ],
        Vec::new(),
    )
}

/// The nodes an author creates from the palette. A parameter node reads a
/// graph variable, so it is made from the variable rather than listed here.
fn node_kinds() -> Vec<NodeKindDescriptor> {
    vec![
        constant(
            Keys::NODE_CONSTANT_FLOAT,
            "Float",
            Keys::PORT_CONSTANT_FLOAT_VALUE,
            Keys::TYPE_FLOAT,
            GraphValue::F64(0.0),
        ),
        constant(
            Keys::NODE_CONSTANT_VEC2,
            "Vector 2",
            Keys::PORT_CONSTANT_VEC2_VALUE,
            Keys::TYPE_VEC2,
            GraphValue::Vec2([0.0, 0.0]),
        ),
        constant(
            Keys::NODE_CONSTANT_VEC3,
            "Vector 3",
            Keys::PORT_CONSTANT_VEC3_VALUE,
            Keys::TYPE_VEC3,
            GraphValue::Vec3([0.0, 0.0, 0.0]),
        ),
        constant(
            Keys::NODE_CONSTANT_VEC4,
            "Vector 4",
            Keys::PORT_CONSTANT_VEC4_VALUE,
            Keys::TYPE_VEC4,
            GraphValue::Vec4([0.0, 0.0, 0.0, 0.0]),
        ),
        constant(
            Keys::NODE_CONSTANT_COLOR,
            "Color",
            Keys::PORT_CONSTANT_COLOR_VALUE,
            Keys::TYPE_COLOR,
            GraphValue::Color([1.0, 1.0, 1.0, 1.0]),
        ),
        arithmetic(Keys::NODE_ADD, "Add"),
        arithmetic(Keys::NODE_SUBTRACT, "Subtract"),
        arithmetic(Keys::NODE_MULTIPLY, "Multiply"),
        arithmetic(Keys::NODE_DIVIDE, "Divide"),
        node_kind(
            Keys::NODE_VERTEX_UV,
            "Vertex UV",
            "Input",
            vec![output(Keys::PORT_VERTEX_UV_VALUE, "UV", Keys::TYPE_VEC2)],
            Vec::new(),
        ),
        node_kind(
            Keys::NODE_SAMPLE_TEXTURE_2D,
            "Sample Texture 2D",
            "Texture",
            vec![
                input(Keys::PORT_SAMPLE_TEXTURE, "Texture", Keys::TYPE_TEXTURE_2D),
                input(Keys::PORT_SAMPLE_UV, "UV", Keys::TYPE_VEC2),
                output(Keys::PORT_SAMPLE_COLOR, "Color", Keys::TYPE_COLOR),
            ],
            Vec::new(),
        ),
        node_kind(
            Keys::NODE_OUTPUT_UNLIT,
            "Unlit Output",
            "Output",
            vec![
                input(Keys::PORT_UNLIT_COLOR, "Color", Keys::TYPE_COLOR),
                input(Keys::PORT_UNLIT_ALPHA, "Alpha", Keys::TYPE_FLOAT),
            ],
            Vec::new(),
        ),
        node_kind(
            Keys::NODE_OUTPUT_PBR,
            "PBR Output",
            "Output",
            vec![
                input(Keys::PORT_PBR_ALBEDO, "Albedo", Keys::TYPE_COLOR),
                input(Keys::PORT_PBR_NORMAL, "Normal", Keys::TYPE_VEC3),
                input(Keys::PORT_PBR_METALLIC, "Metallic", Keys::TYPE_FLOAT),
                input(Keys::PORT_PBR_ROUGHNESS, "Roughness", Keys::TYPE_FLOAT),
                input(Keys::PORT_PBR_EMISSION, "Emission", Keys::TYPE_COLOR),
                input(Keys::PORT_PBR_AO, "AO", Keys::TYPE_FLOAT),
                input(Keys::PORT_PBR_ALPHA, "Alpha", Keys::TYPE_FLOAT),
            ],
            Vec::new(),
        ),
    ]
}

/// A blue color feeding an unlit output.
fn unlit_template() -> GraphTemplate {
    let kinds = node_kinds();
    let kind = |key: &str| {
        kinds
            .iter()
            .find(|kind| kind.reference.key.as_str() == key)
            .expect("the template's node kinds are in the schema")
    };
    let mut color = kind(Keys::NODE_CONSTANT_COLOR)
        .instantiate([64.0, 96.0], None)
        .expect("a top-level shader node");
    color.properties.insert(
        key_ref(Keys::PROPERTY_VALUE).key,
        GraphValue::Color([0.18, 0.48, 0.92, 1.0]),
    );
    let output = kind(Keys::NODE_OUTPUT_UNLIT)
        .instantiate([408.0, 96.0], None)
        .expect("a top-level shader node");
    let edge = GraphEdge {
        id: acacia_graph::EdgeId::new(),
        kind: key_ref(Keys::EDGE_VALUE),
        from: GraphEndpoint {
            node: color.id,
            port: Some(color.ports[0].id),
        },
        to: GraphEndpoint {
            node: output.id,
            port: Some(output.ports[0].id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    };
    let mut document = GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION);
    document.nodes = vec![color, output];
    document.edges = vec![edge];
    GraphTemplate {
        reference: key_ref(UNLIT_TEMPLATE),
        display_name: "Shader Graph".to_string(),
        document,
        name_setting: None,
    }
}
