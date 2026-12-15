//! The graph domains package and project editors declare. A domain's schema
//! is data the session builds its palette, nodes, edges and new assets from;
//! its connection rule and validation run through hooks the extension load
//! installs. A domain no editor declares keeps the generic behavior: the
//! palette offers the kinds a document already holds and ports connect by
//! type.

use std::sync::Arc;

use acacia_graph::{
    ConnectionDecision, ConnectionEnd, GraphChoice, GraphDiagnostic, GraphDocument, GraphEdge, GraphSchema,
    PropertyDescriptor, exact_type_connection,
};

use super::*;
use crate::graph_authoring::GraphTemplateOption;

type Hooks = Box<dyn GraphSchemaHooks + Send>;

/// Failure running a graph domain editor's schema hooks.
#[derive(Debug, thiserror::Error)]
pub enum GraphSchemaHookError {
    #[error("no editor reads choices for the graph domain '{domain}'")]
    UnsupportedChoiceDomain { domain: String },
    #[error("No running editor declares the graph domain '{domain}'")]
    DomainUnavailable { domain: String },
    #[error("it decided {decided} of {expected} connections")]
    ConnectionCountMismatch { decided: usize, expected: usize },
    #[error(transparent)]
    RustEditor(#[from] acacia_editor_host::managed_editor::RustEditorCallError),
    #[error("{0}")]
    DecodeReply(#[from] serde_json::Error),
}

/// Runs what a graph domain's editor decides beyond its schema.
pub trait GraphSchemaHooks: std::fmt::Debug {
    /// The domain's decision on each proposed connection of `graph`, in
    /// order.
    fn connections(
        &self,
        graph: &GraphDocument,
        proposals: &[GraphConnectionProposal<'_>],
    ) -> Result<Vec<ConnectionDecision>, GraphSchemaHookError>;

    /// What the domain finds wrong with `graph`.
    fn validate(&self, domain: &str, graph: &GraphDocument) -> Result<Vec<GraphDiagnostic>, GraphSchemaHookError>;

    /// What a domain's editor reads from assets for a sourced property.
    fn property_choices(&self, request: &GraphChoiceRequest) -> Result<Vec<GraphChoice>, GraphSchemaHookError> {
        Err(GraphSchemaHookError::UnsupportedChoiceDomain {
            domain: request.domain.clone(),
        })
    }
}

/// A sourced property's question to the editor of `domain`: what `source`
/// offers in `files`, narrowed by `filter`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphChoiceRequest {
    pub domain: String,
    pub source: String,
    pub filter: Option<String>,
    pub files: Vec<std::path::PathBuf>,
}

/// A connection the editor asks a domain about: an output and an input of
/// the graph's nodes, which may be one node.
#[derive(Clone, Copy, Debug)]
pub struct GraphConnectionProposal<'a> {
    pub output: ConnectionEnd<'a>,
    pub input: ConnectionEnd<'a>,
}

/// The installed schemas and the hooks that run them.
#[derive(Debug, Default)]
pub(super) struct GraphSchemas {
    schemas: Vec<Arc<GraphSchema>>,
    hooks: Option<Hooks>,
}

impl GraphSchemas {
    pub(super) fn get(&self, domain: &DescriptorKey) -> Option<&GraphSchema> {
        self.shared(domain).map(Arc::as_ref)
    }

    /// The schema as a snapshot carries it off the session.
    pub(super) fn shared(&self, domain: &DescriptorKey) -> Option<&Arc<GraphSchema>> {
        self.schemas.iter().find(|schema| &schema.domain.key == domain)
    }

    /// What the schema of `graph` declares for `property` on `node`.
    pub(super) fn declared_property(
        &self,
        graph: &GraphDocument,
        node: &GraphNode,
        property: &DescriptorKey,
    ) -> Option<&PropertyDescriptor> {
        self.get(&graph.domain.key)?
            .node_kind(&node.kind.key)?
            .properties
            .iter()
            .find(|declared| &declared.reference.key == property)
    }

    /// What an editor field for `property` on `node` edits: the value the
    /// node holds, else what its schema starts an unset field from.
    pub(super) fn field_value(
        &self,
        graph: &GraphDocument,
        node: &GraphNode,
        property: &DescriptorKey,
    ) -> Option<GraphValue> {
        node.properties
            .get(property)
            .cloned()
            .or_else(|| self.declared_property(graph, node, property)?.field_value())
    }

    /// What the schema of `graph` declares for `property` on `edge`.
    pub(super) fn declared_edge_property(
        &self,
        graph: &GraphDocument,
        edge: &GraphEdge,
        property: &DescriptorKey,
    ) -> Option<&PropertyDescriptor> {
        self.get(&graph.domain.key)?
            .edge_kind(&edge.kind.key)?
            .properties
            .iter()
            .find(|declared| &declared.reference.key == property)
    }

    /// What an editor field for `property` on `edge` edits, as
    /// [`field_value`](Self::field_value) does for a node.
    pub(super) fn edge_field_value(
        &self,
        graph: &GraphDocument,
        edge: &GraphEdge,
        property: &DescriptorKey,
    ) -> Option<GraphValue> {
        edge.properties
            .get(property)
            .cloned()
            .or_else(|| self.declared_edge_property(graph, edge, property)?.field_value())
    }

    /// Decide each proposal in `graph`. A domain whose editor runs decides
    /// for itself; one whose editor failed refuses with its error; any other
    /// connects ports of one type.
    pub(super) fn decide(
        &self,
        graph: &GraphDocument,
        proposals: &[GraphConnectionProposal<'_>],
    ) -> Vec<ConnectionDecision> {
        let domain = &graph.domain.key;
        let hooks = self.get(domain).and(self.hooks.as_ref());
        let decided = hooks.map(|hooks| {
            hooks.connections(graph, proposals).and_then(|decisions| {
                if decisions.len() == proposals.len() {
                    Ok(decisions)
                } else {
                    Err(GraphSchemaHookError::ConnectionCountMismatch {
                        decided: decisions.len(),
                        expected: proposals.len(),
                    })
                }
            })
        });
        match decided {
            Some(Ok(decisions)) => decisions,
            Some(Err(error)) => proposals
                .iter()
                .map(|_| ConnectionDecision::Rejected {
                    code: "graph.domain_unavailable".to_string(),
                    message: format!("the '{domain}' graph editor cannot decide: {error}"),
                })
                .collect(),
            None => proposals
                .iter()
                .map(|proposal| exact_type_connection(proposal.output, proposal.input))
                .collect(),
        }
    }

    /// What the editor of the asked domain reads, when one is installed.
    pub(super) fn property_choices(
        &self,
        request: &GraphChoiceRequest,
    ) -> Option<Result<Vec<GraphChoice>, GraphSchemaHookError>> {
        let domain = DescriptorKey::new(&request.domain).ok()?;
        self.get(&domain)?;
        Some(self.hooks.as_ref()?.property_choices(request))
    }

    /// What `graph` leaves unset that its schema requires, then what the
    /// domain's editor reports; nothing for a domain none declares.
    fn validate(&self, graph: &GraphDocument) -> Vec<GraphDiagnostic> {
        let Some(schema) = self.get(&graph.domain.key) else {
            return Vec::new();
        };
        let mut diagnostics = missing_required_properties(schema, graph);
        let Some(hooks) = self.hooks.as_ref() else {
            return diagnostics;
        };
        match hooks.validate(graph.domain.key.as_str(), graph) {
            Ok(reported) => diagnostics.extend(reported),
            Err(error) => diagnostics.push(GraphDiagnostic::warning(
                "graph.domain_unavailable",
                format!(
                    "the '{}' graph editor could not validate the graph: {error}",
                    graph.domain.key
                ),
            )),
        }
        diagnostics
    }
}

/// One error per required property a node or edge of `graph` holds no value
/// for. A reference that names nothing is no value; compilers reject it.
fn missing_required_properties(schema: &GraphSchema, graph: &GraphDocument) -> Vec<GraphDiagnostic> {
    let mut missing = Vec::new();
    for node in &graph.nodes {
        let Some(kind) = schema.node_kind(&node.kind.key) else {
            continue;
        };
        for declared in &kind.properties {
            let held = node.properties.get(&declared.reference.key);
            if declared.required && held.is_none_or(GraphValue::is_nil_reference) {
                missing.push(
                    GraphDiagnostic::error(
                        acacia_graph::GRAPH_REQUIRED_PROPERTY,
                        format!("{} needs a value for {}", kind.title, declared.display_name),
                    )
                    .with_element(GraphElementId::Node(node.id))
                    .with_property(declared.reference.clone()),
                );
            }
        }
    }
    for edge in &graph.edges {
        let Some(kind) = schema.edge_kind(&edge.kind.key) else {
            continue;
        };
        for declared in &kind.properties {
            let held = edge.properties.get(&declared.reference.key);
            if declared.required && held.is_none_or(GraphValue::is_nil_reference) {
                missing.push(
                    GraphDiagnostic::error(
                        acacia_graph::GRAPH_REQUIRED_PROPERTY,
                        format!("{} needs a value for {}", kind.display_name, declared.display_name),
                    )
                    .with_element(GraphElementId::Edge(edge.id))
                    .with_property(declared.reference.clone()),
                );
            }
        }
    }
    missing
}

impl<S: Borrow<EditorSession>> GraphSession<S> {
    /// The documents a new Graph asset can start as, in schema order.
    pub fn graph_templates(&self) -> Vec<GraphTemplateOption> {
        self.graph()
            .schemas
            .schemas
            .iter()
            .flat_map(|schema| &schema.templates)
            .map(|template| GraphTemplateOption {
                key: template.reference.key.to_string(),
                label: template.display_name.clone(),
            })
            .collect()
    }

    pub(super) fn graph_template(&self, key: &str) -> Option<&acacia_graph::GraphTemplate> {
        let key = DescriptorKey::new(key).ok()?;
        self.graph()
            .schemas
            .schemas
            .iter()
            .find_map(|schema| schema.template(&key))
    }
}

impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    /// Install the graph domains the loaded editors declare and the hooks
    /// that run them, replacing what an earlier extension load installed.
    pub fn replace_graph_schemas(&mut self, schemas: Vec<GraphSchema>, hooks: Option<Hooks>) -> EditorCommandResult {
        self.graph_mut().schemas = GraphSchemas {
            schemas: schemas.into_iter().map(Arc::new).collect(),
            hooks,
        };
        self.refresh_graph_diagnostics();
        EditorCommandResult::succeeded("Graph schemas refreshed.", "extensions", GRAPH_REFRESH_HINTS.to_vec())
    }

    /// Ask the open Graph's domain what it finds wrong with the current
    /// source.
    pub(super) fn refresh_graph_diagnostics(&mut self) {
        let Some(session) = self.graph().session.as_ref() else {
            return;
        };
        let graph = session.source().graph();
        let mut diagnostics = self.graph().schemas.validate(graph);
        diagnostics.extend(self.reference_diagnostics(graph));
        if let Some(session) = self.graph_mut().session.as_mut() {
            session.set_domain_diagnostics(diagnostics);
        }
    }
}
