//! The graph domains package and project editors declare. A domain's schema
//! is data the session builds its palette, nodes, edges and new assets from;
//! its connection rule and validation run through hooks the extension load
//! installs. A domain no editor declares keeps the generic behavior: the
//! palette offers the kinds a document already holds and ports connect by
//! type.

use acacia_graph::{
    exact_type_connection, ConnectionDecision, ConnectionEnd, GraphDiagnostic, GraphDocument,
    GraphSchema,
};

use super::*;
use crate::graph_authoring::GraphTemplateOption;

type Hooks = Box<dyn GraphSchemaHooks + Send>;

/// Runs what a graph domain's editor decides beyond its schema.
pub trait GraphSchemaHooks: std::fmt::Debug {
    /// The domain's decision on each proposed connection of `graph`, in
    /// order.
    fn connections(
        &self,
        graph: &GraphDocument,
        proposals: &[GraphConnectionProposal<'_>],
    ) -> Result<Vec<ConnectionDecision>, String>;

    /// What the domain finds wrong with `graph`.
    fn validate(&self, domain: &str, graph: &GraphDocument)
    -> Result<Vec<GraphDiagnostic>, String>;
}

/// A connection the editor asks a domain about: an output and an input on
/// two nodes of the graph.
#[derive(Clone, Copy, Debug)]
pub struct GraphConnectionProposal<'a> {
    pub output: ConnectionEnd<'a>,
    pub input: ConnectionEnd<'a>,
}

/// The installed schemas and the hooks that run them.
#[derive(Debug, Default)]
pub(super) struct GraphSchemas {
    schemas: Vec<GraphSchema>,
    hooks: Option<Hooks>,
}

impl GraphSchemas {
    pub(super) fn get(&self, domain: &DescriptorKey) -> Option<&GraphSchema> {
        self.schemas
            .iter()
            .find(|schema| &schema.domain.key == domain)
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
                    Err(format!(
                        "it decided {} of {} connections",
                        decisions.len(),
                        proposals.len()
                    ))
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

    /// What the domain's editor reports for `graph`; nothing for a domain
    /// none runs.
    fn validate(&self, graph: &GraphDocument) -> Vec<GraphDiagnostic> {
        let Some(hooks) = self.get(&graph.domain.key).and(self.hooks.as_ref()) else {
            return Vec::new();
        };
        hooks
            .validate(graph.domain.key.as_str(), graph)
            .unwrap_or_else(|error| {
                vec![GraphDiagnostic::warning(
                    "graph.domain_unavailable",
                    format!(
                        "the '{}' graph editor could not validate the graph: {error}",
                        graph.domain.key
                    ),
                )]
            })
    }
}

impl EditorSession {
    /// Install the graph domains the loaded editors declare and the hooks
    /// that run them, replacing what an earlier extension load installed.
    pub fn replace_graph_schemas(
        &mut self,
        schemas: Vec<GraphSchema>,
        hooks: Option<Hooks>,
    ) -> EditorCommandResult {
        self.graph.schemas = GraphSchemas { schemas, hooks };
        self.refresh_graph_diagnostics();
        EditorCommandResult::succeeded(
            "Graph schemas refreshed.",
            "extensions",
            GRAPH_REFRESH_HINTS.to_vec(),
        )
    }

    /// The documents a new Graph asset can start as, in schema order.
    pub fn graph_templates(&self) -> Vec<GraphTemplateOption> {
        self.graph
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

    pub(in crate::session) fn graph_template(
        &self,
        key: &str,
    ) -> Option<&acacia_graph::GraphTemplate> {
        let key = DescriptorKey::new(key).ok()?;
        self.graph
            .schemas
            .schemas
            .iter()
            .find_map(|schema| schema.template(&key))
    }

    /// Ask the open Graph's domain what it finds wrong with the current
    /// source.
    pub(super) fn refresh_graph_diagnostics(&mut self) {
        let Some(session) = self.graph.session.as_ref() else {
            return;
        };
        let diagnostics = self.graph.schemas.validate(session.source().graph());
        if let Some(session) = self.graph.session.as_mut() {
            session.set_domain_diagnostics(diagnostics);
        }
    }
}
