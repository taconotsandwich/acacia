//! The graph domains package and project editors declare. A domain's schema
//! is data the session builds its palette, nodes, edges and new assets from;
//! its connection rule, validation, context actions and search entries run
//! through hooks the extension load installs or in-process providers. A domain
//! no editor declares keeps the generic behavior: the palette offers the kinds
//! a document already holds and ports connect by type.

use std::fmt;
use std::sync::Arc;

use acacia_graph::{
    ConnectionDecision, ConnectionEnd, GraphActionError, GraphActionOutcome, GraphChoice, GraphContextAction,
    GraphContextTarget, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphEdge, GraphSchema, GraphSchemaProvider,
    GraphSubgraphDescriptor, NodeKindDescriptor, PropertyDescriptor, exact_type_connection,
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
    ActionRejected(#[from] GraphActionError),
    #[error(transparent)]
    RustEditor(#[from] acacia_editor_host::managed_editor::RustEditorCallError),
    #[error(transparent)]
    ManagedEditor(#[from] acacia_editor_host::managed_editor::ManagedEditorInvokeError),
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

    /// Subgraph interface descriptor derived from `subgraph`, if supported.
    fn subgraph_descriptor(
        &self,
        _domain: &str,
        _subgraph: &GraphDocument,
    ) -> Result<Option<GraphSubgraphDescriptor>, GraphSchemaHookError> {
        Ok(None)
    }

    /// Custom context menu actions offered for `target` in `graph`.
    fn context_actions(
        &self,
        _graph: &GraphDocument,
        _target: &GraphContextTarget,
    ) -> Result<Vec<GraphContextAction>, GraphSchemaHookError> {
        Ok(Vec::new())
    }

    /// Execute one custom context action for `target` in `graph`.
    fn execute_context_action(
        &self,
        _graph: &GraphDocument,
        action_id: &str,
        _target: &GraphContextTarget,
    ) -> Result<GraphActionOutcome, GraphSchemaHookError> {
        Err(GraphSchemaHookError::ActionRejected(GraphActionError::UnknownAction {
            id: action_id.to_owned(),
        }))
    }

    /// Dynamic search entries offered for `query` in `graph`.
    fn search_entries(
        &self,
        _graph: &GraphDocument,
        _query: &str,
    ) -> Result<Vec<NodeKindDescriptor>, GraphSchemaHookError> {
        Ok(Vec::new())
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

/// The installed schemas, hooks, and in-process providers that run them.
#[derive(Default)]
pub(super) struct GraphSchemas {
    schemas: Vec<Arc<GraphSchema>>,
    hooks: Option<Hooks>,
    providers: BTreeMap<DescriptorKey, Arc<dyn GraphSchemaProvider>>,
}

impl fmt::Debug for GraphSchemas {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphSchemas")
            .field("schemas", &self.schemas)
            .field("hooks", &self.hooks)
            .field("providers", &self.providers.keys().collect::<Vec<_>>())
            .finish()
    }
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
        if let Some(provider) = self.providers.get(domain) {
            return proposals
                .iter()
                .map(|proposal| provider.connection_policy(graph, proposal.output, proposal.input))
                .collect();
        }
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
        if let Some(provider) = self.providers.get(&domain) {
            return Some(
                provider
                    .property_choices(&request.source, request.filter.as_deref(), &request.files)
                    .map_err(|error| GraphSchemaHookError::ActionRejected(GraphActionError::Domain(Box::new(error)))),
            );
        }
        self.get(&domain)?;
        Some(self.hooks.as_ref()?.property_choices(request))
    }

    /// Custom context menu actions offered for `target` in `graph`.
    pub(super) fn context_actions(
        &self,
        graph: &GraphDocument,
        target: &GraphContextTarget,
    ) -> Result<Vec<GraphContextAction>, GraphSchemaHookError> {
        let domain = &graph.domain.key;
        if let Some(provider) = self.providers.get(domain) {
            return Ok(provider.context_actions(graph, target));
        }
        let Some(hooks) = self.get(domain).and(self.hooks.as_ref()) else {
            return Ok(Vec::new());
        };
        hooks.context_actions(graph, target)
    }

    /// Execute one custom context menu action for `target` in `graph`.
    pub(super) fn execute_context_action(
        &self,
        graph: &GraphDocument,
        action_id: &str,
        target: &GraphContextTarget,
    ) -> Result<GraphActionOutcome, GraphSchemaHookError> {
        let domain = &graph.domain.key;
        if let Some(provider) = self.providers.get(domain) {
            return provider
                .execute_context_action(graph, action_id, target)
                .map_err(GraphSchemaHookError::ActionRejected);
        }
        let Some(hooks) = self.get(domain).and(self.hooks.as_ref()) else {
            return Err(GraphSchemaHookError::ActionRejected(GraphActionError::UnknownAction {
                id: action_id.to_owned(),
            }));
        };
        hooks.execute_context_action(graph, action_id, target)
    }

    /// Dynamic search entries offered for `query` in `graph`.
    pub(super) fn search_entries(
        &self,
        graph: &GraphDocument,
        query: &str,
    ) -> Result<Vec<NodeKindDescriptor>, GraphSchemaHookError> {
        let domain = &graph.domain.key;
        if let Some(provider) = self.providers.get(domain) {
            return Ok(provider.search_entries(graph, query));
        }
        let Some(hooks) = self.get(domain).and(self.hooks.as_ref()) else {
            return Ok(Vec::new());
        };
        hooks.search_entries(graph, query)
    }

    /// Subgraph interface descriptor derived from `subgraph`, if declared.
    pub(super) fn subgraph_descriptor(
        &self,
        subgraph: &GraphDocument,
    ) -> Result<Option<GraphSubgraphDescriptor>, GraphSchemaHookError> {
        let domain = &subgraph.domain.key;
        if let Some(provider) = self.providers.get(domain) {
            return Ok(provider.subgraph_descriptor(subgraph));
        }
        let Some(hooks) = self.get(domain).and(self.hooks.as_ref()) else {
            return Ok(None);
        };
        hooks.subgraph_descriptor(domain.as_str(), subgraph)
    }

    /// What `graph` leaves unset that its schema requires, then what the
    /// domain's editor reports; nothing for a domain none declares.
    fn validate(&self, graph: &GraphDocument) -> Vec<GraphDiagnostic> {
        let Some(schema) = self.get(&graph.domain.key) else {
            return Vec::new();
        };
        let mut diagnostics = missing_required_properties(schema, graph);
        if let Some(provider) = self.providers.get(&graph.domain.key) {
            let mut reported = GraphDiagnostics::new();
            provider.validate(graph, &mut reported);
            diagnostics.extend(reported);
            return diagnostics;
        }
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

    /// Resolve a subgraph's interface descriptor through the domain provider or
    /// hooks.
    pub fn subgraph_descriptor(
        &self,
        subgraph: &GraphDocument,
    ) -> Result<Option<GraphSubgraphDescriptor>, GraphSchemaHookError> {
        self.graph().schemas.subgraph_descriptor(subgraph)
    }
}

impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    /// Install the graph domains the loaded editors declare and the hooks
    /// that run them, replacing what an earlier extension load installed.
    pub fn replace_graph_schemas(&mut self, schemas: Vec<GraphSchema>, hooks: Option<Hooks>) -> EditorCommandResult {
        for schema in &schemas {
            if let Err(error) = schema.validate() {
                return EditorCommandResult::failed(
                    format!("Graph schema '{}' is invalid: {error}", schema.domain.key),
                    "extensions",
                    EditorCommandErrorKind::Validation,
                    Vec::new(),
                );
            }
        }
        let domain = self.graph_mut();
        domain.schemas = GraphSchemas {
            schemas: schemas.into_iter().map(Arc::new).collect(),
            hooks,
            providers: BTreeMap::new(),
        };
        domain.panel_preview_stamps.clear();
        self.refresh_graph_diagnostics();
        EditorCommandResult::succeeded("Graph schemas refreshed.", "extensions", GRAPH_REFRESH_HINTS.to_vec())
    }

    /// Register an in-process [`GraphSchemaProvider`], replacing any prior
    /// schema or provider for its domain.
    pub fn register_graph_schema_provider(&mut self, provider: Arc<dyn GraphSchemaProvider>) -> EditorCommandResult {
        let schema = provider.schema();
        if let Err(error) = schema.validate() {
            return EditorCommandResult::failed(
                format!("Graph schema '{}' is invalid: {error}", schema.domain.key),
                "graph",
                EditorCommandErrorKind::Validation,
                Vec::new(),
            );
        }
        let domain_key = schema.domain.key.clone();
        let domain = self.graph_mut();
        domain
            .schemas
            .schemas
            .retain(|existing| existing.domain.key != domain_key);
        domain.schemas.schemas.push(Arc::new(schema));
        domain.schemas.providers.insert(domain_key, provider);
        domain.panel_preview_stamps.clear();
        self.refresh_graph_diagnostics();
        EditorCommandResult::succeeded(
            "Graph schema provider registered.",
            "graph",
            GRAPH_REFRESH_HINTS.to_vec(),
        )
    }

    /// Ask the domain of `session_id` what it finds wrong with its current
    /// source.
    pub(super) fn refresh_session_diagnostics(&mut self, session_id: GraphSessionId) {
        let Some(session) = self.graph().session(session_id) else {
            return;
        };
        let graph = session.source().graph();
        let mut diagnostics = self.graph().schemas.validate(graph);
        diagnostics.extend(self.reference_diagnostics(graph));
        if let Some(session) = self.graph_mut().session_mut(session_id) {
            session.set_domain_diagnostics(diagnostics);
        }
    }

    /// Ask every open Graph's domain what it finds wrong with its current
    /// source.
    pub(super) fn refresh_graph_diagnostics(&mut self) {
        let session_ids: Vec<GraphSessionId> = self.graph().sessions.keys().copied().collect();
        for session_id in session_ids {
            self.refresh_session_diagnostics(session_id);
        }
    }
}
