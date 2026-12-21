//! The Behavior Graph domain as the editor sees it: state machines and behavior
//! trees nested through regions, a node kind per task type the project's
//! scripts declare, and the graphs a new asset can start as. Diagnostics follow
//! the domain's own compiler, plus what only the task catalog knows.

mod claims;
mod nodes;
mod tasks;
mod templates;

use acacia_core::AssetId;
use acacia_graph::{
    ConnectionDecision, ConnectionEnd, DescriptorRef, EdgeKindDescriptor, GraphAssetResolveError, GraphAssetResolver,
    GraphCapabilities, GraphCompileContext, GraphCompiler, GraphDiagnostic, GraphDiagnostics, GraphDocument,
    GraphSchema, GraphSchemaProvider, GraphTargetProfile, GraphTypeDescriptor,
};

use super::catalog::BehaviorTaskCatalog;
use super::compiler::BehaviorGraphCompiler;
use super::keys::{BEHAVIOR_GRAPH_DOMAIN_VERSION, BehaviorGraphDescriptorKeys as Keys, behavior_graph_domain, key_ref};

/// The domain's schema, over the task catalog of one project's build.
pub struct BehaviorGraphSchema {
    catalog: BehaviorTaskCatalog,
}

impl BehaviorGraphSchema {
    pub fn new(catalog: BehaviorTaskCatalog) -> Self {
        Self { catalog }
    }
}

impl GraphSchemaProvider for BehaviorGraphSchema {
    fn schema(&self) -> GraphSchema {
        let mut nodes = nodes::node_kinds();
        nodes.extend(tasks::task_kinds(&self.catalog));
        nodes.extend(tasks::leaf_presets(&self.catalog));
        GraphSchema {
            domain: behavior_graph_domain(),
            version: BEHAVIOR_GRAPH_DOMAIN_VERSION,
            capabilities: GraphCapabilities::GROUPS | GraphCapabilities::NOTES,
            types: [
                (Keys::TYPE_TRANSITION, "Transition"),
                (Keys::TYPE_BOOL, "Bool"),
                (Keys::TYPE_INT, "Int"),
                (Keys::TYPE_FLOAT, "Float"),
                (Keys::TYPE_STRING, "String"),
                (Keys::TYPE_ENUM, "Enum"),
                (Keys::TYPE_ASSET, "Asset"),
                (Keys::TYPE_IDENTIFIER, "Identifier"),
                (Keys::TYPE_LIST, "List"),
            ]
            .into_iter()
            .map(|(key, name)| GraphTypeDescriptor {
                reference: key_ref(key),
                display_name: name.to_string(),
                color: None,
                variable_type: None,
            })
            .collect(),
            edges: vec![EdgeKindDescriptor {
                reference: key_ref(Keys::EDGE_TRANSITION),
                display_name: "Transition".to_string(),
                properties: nodes::transition_properties(),
                port_types: vec![key_ref(Keys::TYPE_TRANSITION)],
            }],
            nodes,
            templates: templates::templates(),
            settings: Vec::new(),
            variable_types: Vec::new(),
            point_surfaces: Vec::new(),
            node_previews: Vec::new(),
            subgraphs: Vec::new(),
        }
    }

    /// What the compiler would report, so the editor shows it on the nodes
    /// before the asset imports, and what the catalog says about typed tasks,
    /// which the compiler cannot see.
    fn validate(&self, graph: &GraphDocument, out: &mut GraphDiagnostics) {
        let target = GraphTargetProfile::default();
        let mut resolver = AnyAsset;
        let mut context = GraphCompileContext::new(&target, &mut resolver);
        match BehaviorGraphCompiler::new().compile(graph, &mut context) {
            Ok(_) => out.extend(context.finish().1),
            Err(failure) if failure.diagnostics.is_empty() => {
                out.push(GraphDiagnostic::error("behavior.compile", failure.message));
            }
            Err(failure) => out.extend(failure.diagnostics),
        }
        tasks::check_tasks(&self.catalog, graph, out);
    }

    /// A transition joins two states of one state machine, and may return to
    /// the state it left.
    fn connection_policy(
        &self,
        _graph: &GraphDocument,
        output: ConnectionEnd<'_>,
        input: ConnectionEnd<'_>,
    ) -> ConnectionDecision {
        if output.port.data_type != input.port.data_type {
            return ConnectionDecision::Rejected {
                code: "behavior.port_type".to_string(),
                message: "these ports do not join".to_string(),
            };
        }
        if output.node.parent != input.node.parent {
            return ConnectionDecision::Rejected {
                code: "behavior.transition_region".to_string(),
                message: "a transition joins two states of one state machine".to_string(),
            };
        }
        ConnectionDecision::Allowed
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
