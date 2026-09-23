//! The Animation Graph schema an editor authors against. Validation runs the
//! compiler's own front end, so the schema and the build cannot disagree about
//! which graphs are valid.

mod conform;
mod connect;
mod nodes;
mod properties;
mod types;

use std::sync::LazyLock;

use acacia_graph::{
    ConnectionDecision, ConnectionEnd, EdgeKindDescriptor, GraphCapabilities, GraphDiagnostics,
    GraphDocument, GraphSchema, GraphSchemaProvider, NodeKindDescriptor, descriptor,
};

use super::compiler::check;
use super::keys::{
    ANIMATION_GRAPH_DOMAIN_VERSION, AnimationGraphDescriptorKeys as Keys, animation_graph_domain,
};

pub(super) use conform::{conform, node_unsupported};

static NODE_KINDS: LazyLock<Vec<NodeKindDescriptor>> = LazyLock::new(nodes::nodes);

/// The catalogued node kind named `key`, if the schema declares one.
pub(super) fn node_kind(key: &str) -> Option<&'static NodeKindDescriptor> {
    NODE_KINDS
        .iter()
        .find(|kind| kind.reference.key.as_str() == key)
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
            domain: animation_graph_domain(),
            version: ANIMATION_GRAPH_DOMAIN_VERSION,
            capabilities: GraphCapabilities::VARIABLES
                | GraphCapabilities::GROUPS
                | GraphCapabilities::NOTES,
            types: types::types(),
            edges: vec![EdgeKindDescriptor {
                reference: descriptor(Keys::EDGE_POSE).expect("static pose edge descriptor"),
                display_name: "Pose".into(),
                properties: Vec::new(),
                port_types: Vec::new(),
            }],
            nodes: NODE_KINDS.clone(),
            templates: Vec::new(),
        }
    }

    fn validate(&self, graph: &GraphDocument, out: &mut GraphDiagnostics) {
        if let Err(failure) = check(graph, out) {
            out.extend(failure.diagnostics);
        }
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
