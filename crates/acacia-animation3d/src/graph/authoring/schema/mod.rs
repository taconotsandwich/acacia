//! The Animation Graph schema an editor authors against. Validation runs the
//! compiler's own front end, so the schema and the build cannot disagree about
//! which graphs are valid.

mod authoring;
mod conform;
mod connect;
mod nodes;
mod properties;
mod types;

use std::sync::LazyLock;

use acacia_graph::{
    ConnectionDecision, ConnectionEnd, EdgeKindDescriptor, GRAPH_REQUIRED_PROPERTY, GraphCapabilities,
    GraphDiagnostics, GraphDocument, GraphSchema, GraphSchemaProvider, GraphTemplate, NodeKindDescriptor, descriptor,
};

use super::compiler::check;
use super::keys::{ANIMATION_GRAPH_DOMAIN_VERSION, AnimationGraphDescriptorKeys as Keys, animation_graph_domain};

pub(super) use conform::{conform, node_unsupported};

static NODE_KINDS: LazyLock<Vec<NodeKindDescriptor>> = LazyLock::new(nodes::nodes);
static TEMPLATE: LazyLock<GraphTemplate> = LazyLock::new(authoring::rest_pose_template);

/// The catalogued node kind named `key`, if the schema declares one.
pub(super) fn node_kind(key: &str) -> Option<&'static NodeKindDescriptor> {
    NODE_KINDS.iter().find(|kind| kind.reference.key.as_str() == key)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AnimationGraphSchema;

impl AnimationGraphSchema {
    pub const fn new() -> Self {
        Self
    }
}

impl GraphSchemaProvider for AnimationGraphSchema {
    fn schema(&self) -> GraphSchema {
        GraphSchema {
            settings: authoring::settings(),
            variable_types: authoring::variable_types(),
            point_surfaces: authoring::point_surfaces(),
            node_previews: Vec::new(),
            subgraphs: Vec::new(),
            domain: animation_graph_domain(),
            version: ANIMATION_GRAPH_DOMAIN_VERSION,
            capabilities: GraphCapabilities::VARIABLES | GraphCapabilities::GROUPS | GraphCapabilities::NOTES,
            types: types::types(),
            edges: vec![EdgeKindDescriptor {
                reference: descriptor(Keys::EDGE_POSE).expect("static pose edge descriptor"),
                display_name: "Pose".into(),
                properties: Vec::new(),
                port_types: Vec::new(),
            }],
            nodes: NODE_KINDS.clone(),
            templates: vec![TEMPLATE.clone()],
        }
    }

    /// Everything the compiler's front end finds, but for unset required
    /// properties: an editor reports each of those from the schema, where
    /// lowering would stop at the first.
    fn validate(&self, graph: &GraphDocument, out: &mut GraphDiagnostics) {
        let mut found = GraphDiagnostics::new();
        if let Err(failure) = check(graph, &mut found) {
            found.extend(failure.diagnostics);
        }
        out.extend(
            found
                .into_vec()
                .into_iter()
                .filter(|diagnostic| diagnostic.code != GRAPH_REQUIRED_PROPERTY),
        );
    }

    fn connection_policy(
        &self,
        graph: &GraphDocument,
        output: ConnectionEnd<'_>,
        input: ConnectionEnd<'_>,
    ) -> ConnectionDecision {
        connect::connection_policy(graph, output, input)
    }
}
