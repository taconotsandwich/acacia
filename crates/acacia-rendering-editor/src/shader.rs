//! The Shader Graph domain: its value types, its one edge kind, the nodes
//! acacia-shader declares and the unlit graph a new asset starts as.
//! Connections and diagnostics follow the domain's own compiler.

use acacia_core::AssetId;
use acacia_editor_rs::graph_schema;
use acacia_graph::{
    ConnectionDecision, ConnectionEnd, DescriptorRef, EdgeKindDescriptor, GraphAssetResolveError, GraphAssetResolver,
    GraphCapabilities, GraphCompileContext, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphEdge, GraphEndpoint,
    GraphId, GraphSchema, GraphSchemaProvider, GraphTargetProfile, GraphTemplate, GraphTypeDescriptor, GraphValue,
    descriptor, exact_type_connection, refuse_self_connection,
};
use acacia_shader::{
    SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphDescriptorKeys as Keys, compile_shader_graph, compile_shader_subgraph,
    shader_graph_domain, shader_graph_is_subgraph, shader_graph_node_kinds, shader_graph_port_is_polymorphic,
};

/// The key of the template a new Shader Graph asset starts as.
pub const UNLIT_TEMPLATE: &str = "acacia.shader.template.unlit";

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
            variable_types: Vec::new(),
            point_surfaces: Vec::new(),
            node_previews: Vec::new(),
            subgraphs: Vec::new(),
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
            templates: vec![unlit_template()],
        }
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

/// A blue color feeding an unlit output.
fn unlit_template() -> GraphTemplate {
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
