//! The Shader Graph domain: its value types, its one edge kind, the nodes
//! acacia-shader declares and the starter graphs a new asset begins from.
//! Connections, subgraph interfaces and diagnostics follow the domain's own
//! compiler.

use acacia_core::{AssetId, PortDirection, VariableScope};
use acacia_editor_rs::graph_schema;
use acacia_graph::{
    ConnectionDecision, ConnectionEnd, DescriptorRef, EdgeKindDescriptor, GraphAssetResolveError, GraphAssetResolver,
    GraphAssetValue, GraphCapabilities, GraphCompileContext, GraphDiagnostic, GraphDiagnostics, GraphDocument,
    GraphEdge, GraphEndpoint, GraphId, GraphSchema, GraphSchemaProvider, GraphSubgraphDescriptor, GraphSubgraphPort,
    GraphSubgraphSpec, GraphTargetProfile, GraphTemplate, GraphTypeDescriptor, GraphValue, GraphVariable, VariableId,
    VariableTypeDescriptor, descriptor, exact_type_connection, refuse_self_connection,
};
use acacia_shader::{
    SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphDescriptorKeys as Keys, ShaderGraphValue, ShaderSubgraphPortDefault,
    ShaderSubgraphValueType, compile_shader_graph, compile_shader_subgraph, shader_graph_domain,
    shader_graph_is_subgraph, shader_graph_node_kinds, shader_graph_port_is_polymorphic, shader_subgraph_interface,
};

/// The key of the template a new unlit Shader Graph asset starts as.
pub const UNLIT_TEMPLATE: &str = "acacia.shader.template.unlit";
/// The key of the template a new PBR Shader Graph asset starts as.
pub const PBR_TEMPLATE: &str = "acacia.shader.template.pbr";
/// The key of the template a new Shader Subgraph asset starts as.
pub const SUBGRAPH_TEMPLATE: &str = "acacia.shader.template.subgraph";

/// The types a polymorphic port takes, as the compiler's numeric
/// expectation lists them.
const NUMERIC_TYPES: [&str; 5] = [
    Keys::TYPE_FLOAT,
    Keys::TYPE_VEC2,
    Keys::TYPE_VEC3,
    Keys::TYPE_VEC4,
    Keys::TYPE_COLOR,
];

/// The types the compiler reads as a Float without loss.
const LOSSLESS_TO_FLOAT: [&str; 3] = [Keys::TYPE_INT, Keys::TYPE_UINT, Keys::TYPE_BOOL];

#[derive(Default)]
pub struct ShaderGraphSchema;

#[graph_schema("acacia.shader")]
impl GraphSchemaProvider for ShaderGraphSchema {
    fn schema(&self) -> GraphSchema {
        GraphSchema {
            settings: Vec::new(),
            variable_types: variable_types(),
            point_surfaces: Vec::new(),
            node_previews: Vec::new(),
            subgraphs: vec![GraphSubgraphSpec {
                node_kind: key_ref(Keys::NODE_SUBGRAPH),
                asset_property: key_ref(Keys::PROPERTY_SUBGRAPH),
            }],
            domain: shader_graph_domain(),
            version: SHADER_GRAPH_DOMAIN_VERSION,
            capabilities: GraphCapabilities::VARIABLES
                | GraphCapabilities::GROUPS
                | GraphCapabilities::NOTES
                | GraphCapabilities::DYNAMIC_PORTS,
            types: [
                (Keys::TYPE_FLOAT, "Float"),
                (Keys::TYPE_VEC2, "Vector 2"),
                (Keys::TYPE_VEC3, "Vector 3"),
                (Keys::TYPE_VEC4, "Vector 4"),
                (Keys::TYPE_COLOR, "Color"),
                (Keys::TYPE_INT, "Int"),
                (Keys::TYPE_UINT, "UInt"),
                (Keys::TYPE_BOOL, "Bool"),
                (Keys::TYPE_TEXTURE_2D, "Texture 2D"),
                (Keys::TYPE_COLOR_SPACE_MODE, "Color Space Mode"),
                (Keys::TYPE_SWIZZLE_MASK, "Swizzle Mask"),
                (Keys::TYPE_WGSL, "WGSL"),
                (Keys::TYPE_VARIABLE, "Variable"),
                (Keys::TYPE_SHADER_SUBGRAPH, "Shader Subgraph"),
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
            nodes: shader_graph_node_kinds(),
            templates: vec![unlit_template(), pbr_template(), subgraph_template()],
        }
    }

    fn subgraph_descriptor(&self, subgraph: &GraphDocument) -> Option<GraphSubgraphDescriptor> {
        let interface = shader_subgraph_interface(subgraph)?;
        let port = |direction: PortDirection, port: acacia_shader::ShaderSubgraphPort| GraphSubgraphPort {
            direction,
            name: port.name,
            data_type: subgraph_value_type(port.value_type),
            default_value: port.default.map(subgraph_port_default),
        };
        let ports = interface
            .inputs
            .into_iter()
            .map(|input| port(PortDirection::Input, input))
            .chain(
                interface
                    .outputs
                    .into_iter()
                    .map(|output| port(PortDirection::Output, output)),
            )
            .collect();
        Some(GraphSubgraphDescriptor {
            asset_id: AssetId::NIL,
            title: "Shader Subgraph".to_string(),
            category: "Subgraph".to_string(),
            ports,
        })
    }

    /// What the compiler would report, so the editor shows it on the nodes
    /// and ports before the asset imports. A Shader Subgraph is checked as
    /// its own import checks it. Validation reads no other graph, so a
    /// Subgraph node reports that its subgraph was not read.
    fn validate(&self, graph: &GraphDocument, out: &mut GraphDiagnostics) {
        let target = GraphTargetProfile::default();
        let mut resolver = AnyAsset;
        let mut context = GraphCompileContext::new(&target, &mut resolver);
        let compiled = if shader_graph_is_subgraph(graph) {
            compile_shader_subgraph(graph, &mut context).map(drop)
        } else {
            compile_shader_graph(graph, &mut context).map(drop)
        };
        match compiled {
            Ok(()) => out.extend(context.finish().1),
            Err(failure) if failure.diagnostics.is_empty() => {
                out.push(GraphDiagnostic::error("shader.compile", failure.message));
            }
            Err(failure) => out.extend(failure.diagnostics),
        }
    }

    /// Polymorphic ports take any numeric type, as the compiler does. A Float
    /// input also takes an Int, UInt or Bool, which the compiler converts
    /// without loss. Every other port takes its own type.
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
        let polymorphic = |end: ConnectionEnd<'_>| {
            shader_graph_port_is_polymorphic(end.node.kind.key.as_str(), end.port.definition.key.as_str())
        };
        if polymorphic(input) || polymorphic(output) {
            if numeric(output) && numeric(input) {
                ConnectionDecision::Allowed
            } else {
                ConnectionDecision::Rejected {
                    code: "graph.port_type".to_string(),
                    message: "polymorphic Shader Graph ports require numeric types".to_string(),
                }
            }
        } else if input.port.data_type.key.as_str() == Keys::TYPE_FLOAT
            && LOSSLESS_TO_FLOAT.contains(&output.port.data_type.key.as_str())
        {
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

fn variable_types() -> Vec<VariableTypeDescriptor> {
    [
        (Keys::TYPE_FLOAT, "Float", GraphValue::F64(0.0)),
        (Keys::TYPE_VEC2, "Vector 2", GraphValue::Vec2([0.0, 0.0])),
        (Keys::TYPE_VEC3, "Vector 3", GraphValue::Vec3([0.0, 0.0, 0.0])),
        (Keys::TYPE_VEC4, "Vector 4", GraphValue::Vec4([0.0, 0.0, 0.0, 0.0])),
        (Keys::TYPE_COLOR, "Color", GraphValue::Color([1.0, 1.0, 1.0, 1.0])),
        (Keys::TYPE_INT, "Int", GraphValue::I64(0)),
        (Keys::TYPE_UINT, "UInt", GraphValue::U64(0)),
        (Keys::TYPE_BOOL, "Bool", GraphValue::Bool(false)),
        (
            Keys::TYPE_TEXTURE_2D,
            "Texture 2D",
            GraphValue::Asset(GraphAssetValue {
                asset: AssetId::NIL,
                expected: Some(key_ref(Keys::TYPE_TEXTURE_2D)),
            }),
        ),
    ]
    .into_iter()
    .map(|(key, display_name, default_value)| VariableTypeDescriptor {
        data_type: key_ref(key),
        display_name: display_name.to_string(),
        default_value: Some(default_value),
    })
    .collect()
}

fn subgraph_value_type(value_type: ShaderSubgraphValueType) -> DescriptorRef {
    key_ref(match value_type {
        ShaderSubgraphValueType::Float => Keys::TYPE_FLOAT,
        ShaderSubgraphValueType::Vec2 => Keys::TYPE_VEC2,
        ShaderSubgraphValueType::Vec3 => Keys::TYPE_VEC3,
        ShaderSubgraphValueType::Vec4 => Keys::TYPE_VEC4,
        ShaderSubgraphValueType::Color => Keys::TYPE_COLOR,
        ShaderSubgraphValueType::Int => Keys::TYPE_INT,
        ShaderSubgraphValueType::UInt => Keys::TYPE_UINT,
        ShaderSubgraphValueType::Bool => Keys::TYPE_BOOL,
        ShaderSubgraphValueType::Texture2D => Keys::TYPE_TEXTURE_2D,
    })
}

fn subgraph_port_default(default: ShaderSubgraphPortDefault) -> GraphValue {
    match default {
        ShaderSubgraphPortDefault::Value(value) => match value {
            ShaderGraphValue::Float(value) => GraphValue::F64(f64::from(value)),
            ShaderGraphValue::Vec2(value) => GraphValue::Vec2(value.map(f64::from)),
            ShaderGraphValue::Vec3(value) => GraphValue::Vec3(value.map(f64::from)),
            ShaderGraphValue::Vec4(value) => GraphValue::Vec4(value.map(f64::from)),
            ShaderGraphValue::Color(value) => GraphValue::Color(value.map(f64::from)),
            ShaderGraphValue::Int(value) => GraphValue::I64(i64::from(value)),
            ShaderGraphValue::UInt(value) => GraphValue::U64(u64::from(value)),
            ShaderGraphValue::Bool(value) => GraphValue::Bool(value),
        },
        ShaderSubgraphPortDefault::VertexUV0 => GraphValue::Enum(key_ref(Keys::DEFAULT_UV0).key),
        ShaderSubgraphPortDefault::Texture2D(asset) => GraphValue::Asset(GraphAssetValue {
            asset,
            expected: Some(key_ref(Keys::TYPE_TEXTURE_2D)),
        }),
    }
}

/// A blue color feeding an unlit output.
fn unlit_template() -> GraphTemplate {
    surface_template(
        UNLIT_TEMPLATE,
        "Shader Graph",
        Keys::NODE_OUTPUT_UNLIT,
        [0.18, 0.48, 0.92, 1.0],
    )
}

/// A neutral color feeding a PBR output.
fn pbr_template() -> GraphTemplate {
    surface_template(
        PBR_TEMPLATE,
        "PBR Shader Graph",
        Keys::NODE_OUTPUT_PBR,
        [0.8, 0.8, 0.8, 1.0],
    )
}

fn surface_template(template_key: &str, display_name: &str, output_key: &str, color_value: [f64; 4]) -> GraphTemplate {
    let kinds = shader_graph_node_kinds();
    let kind = |key: &str| {
        kinds
            .iter()
            .find(|kind| kind.reference.key.as_str() == key)
            .expect("the template's node kinds are in the schema")
    };
    let mut color = kind(Keys::NODE_CONSTANT_COLOR)
        .instantiate([64.0, 96.0], None)
        .expect("a top-level shader node");
    color
        .properties
        .insert(key_ref(Keys::PROPERTY_VALUE).key, GraphValue::Color(color_value));
    let output = kind(output_key)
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
        reference: key_ref(template_key),
        display_name: display_name.to_string(),
        document,
        name_setting: None,
    }
}

/// One Float input feeding one Float subgraph output.
fn subgraph_template() -> GraphTemplate {
    let kinds = shader_graph_node_kinds();
    let kind = |key: &str| {
        kinds
            .iter()
            .find(|kind| kind.reference.key.as_str() == key)
            .expect("the template's node kinds are in the schema")
    };
    let variable = GraphVariable {
        id: VariableId::new(),
        name: "In".to_string(),
        data_type: key_ref(Keys::TYPE_FLOAT),
        scope: VariableScope::Input,
        default_value: Some(GraphValue::F64(0.0)),
        order: 0,
        extensions: Default::default(),
    };
    let mut input = kind(Keys::NODE_SUBGRAPH_INPUT)
        .instantiate([64.0, 96.0], None)
        .expect("a top-level shader node");
    input
        .properties
        .insert(key_ref(Keys::PROPERTY_VARIABLE).key, GraphValue::Variable(variable.id));
    let output = kind(Keys::NODE_OUTPUT_SUBGRAPH)
        .instantiate([408.0, 96.0], None)
        .expect("a top-level shader node");
    let edge = GraphEdge {
        id: acacia_graph::EdgeId::new(),
        kind: key_ref(Keys::EDGE_VALUE),
        from: GraphEndpoint {
            node: input.id,
            port: Some(input.ports[0].id),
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
    document.variables = vec![variable];
    document.nodes = vec![input, output];
    document.edges = vec![edge];
    GraphTemplate {
        reference: key_ref(SUBGRAPH_TEMPLATE),
        display_name: "Shader Subgraph".to_string(),
        document,
        name_setting: None,
    }
}
