//! The graph domains the running Rust editors declare, installed into the
//! session: each schema as data, and hooks that ask the declaring editor
//! about connections and validation.

use crate::session::GraphEditing;
use std::collections::BTreeMap;

use crate::session::schemas::{GraphChoiceRequest, GraphConnectionProposal, GraphSchemaHookError, GraphSchemaHooks};
use acacia_editor::session::EditorSession;
use acacia_graph::{
    ConnectionDecision, GraphActionOutcome, GraphChoice, GraphContextAction, GraphContextTarget, GraphDiagnostic,
    GraphDocument, GraphSchema, GraphSubgraphDescriptor, NodeKindDescriptor,
};
use serde_json::{Value, json};

use acacia_editor_host::extension_hooks::EditorExtensionHooks;
use acacia_editor_host::managed_editor::rust_editor::BoundRustEditor;
use acacia_editor_host::managed_editor::{ExtensionInvocations, ExtensionProvider, RustEditor};

const HOOKS: EditorExtensionHooks = EditorExtensionHooks {
    install: install_graph_schemas,
    reset: reset_graph_schemas,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HOOKS);
}

fn reset_graph_schemas(session: &mut EditorSession) {
    session.graphs_mut().replace_graph_schemas(Vec::new(), None);
}

/// Read the schema of every domain the running `rust` editors declare and
/// install them with hooks into those editors. Returns why any schema could
/// not be read.
fn install_graph_schemas(
    session: &mut EditorSession,
    invocations: &ExtensionInvocations,
    rust: &[RustEditor],
) -> Vec<String> {
    let executable: Vec<_> = rust.iter().map(RustEditor::provider).collect();
    let providers: BTreeMap<String, ExtensionProvider> = invocations
        .graph_schemas(&executable)
        .map(|(domain, provider)| (domain.to_owned(), provider))
        .collect();
    let mut schemas = Vec::new();
    let mut failures = Vec::new();
    let mut bound = BTreeMap::new();
    for editor in rust {
        let provider = editor.provider();
        if !providers.values().any(|owner| *owner == provider) {
            continue;
        }
        match read_schemas(editor) {
            Ok((read, reported)) => {
                schemas.extend(
                    read.into_iter()
                        .filter(|schema| providers.get(schema.domain.key.as_str()) == Some(&provider)),
                );
                failures.extend(reported);
                bound.insert(provider, BoundRustEditor::bind(editor));
            }
            Err(error) => failures.push(format!("The graph schemas are unavailable: {error}")),
        }
    }
    let hooks = (!schemas.is_empty())
        .then(|| Box::new(ExtensionGraphSchemas { providers, rust: bound }) as Box<dyn GraphSchemaHooks + Send>);
    session.graphs_mut().replace_graph_schemas(schemas, hooks);
    failures
}

fn read_schemas(editor: &RustEditor) -> Result<(Vec<GraphSchema>, Vec<String>), String> {
    let reply = editor
        .call("graphSchemas", Value::Null)
        .map_err(|error| error.to_string())?;
    let schemas = serde_json::from_value(reply["schemas"].clone()).map_err(|error| error.to_string())?;
    let failures = serde_json::from_value(reply["failures"].clone()).map_err(|error| error.to_string())?;
    Ok((schemas, failures))
}

#[derive(Debug)]
struct ExtensionGraphSchemas {
    providers: BTreeMap<String, ExtensionProvider>,
    rust: BTreeMap<ExtensionProvider, BoundRustEditor>,
}

impl ExtensionGraphSchemas {
    fn editor(&self, domain: &str) -> Result<&BoundRustEditor, GraphSchemaHookError> {
        self.providers
            .get(domain)
            .and_then(|provider| self.rust.get(provider))
            .ok_or_else(|| GraphSchemaHookError::DomainUnavailable {
                domain: domain.to_owned(),
            })
    }
}

impl GraphSchemaHooks for ExtensionGraphSchemas {
    fn connections(
        &self,
        graph: &GraphDocument,
        proposals: &[GraphConnectionProposal<'_>],
    ) -> Result<Vec<ConnectionDecision>, GraphSchemaHookError> {
        let domain = graph.domain.key.as_str();
        let proposals: Vec<_> = proposals
            .iter()
            .map(|proposal| json!({"output": proposal.output.port.id, "input": proposal.input.port.id}))
            .collect();
        let reply = self.editor(domain)?.call(
            "graphConnections",
            json!({"domain": domain, "graph": graph, "proposals": proposals}),
        )?;
        Ok(serde_json::from_value(reply)?)
    }

    fn validate(&self, domain: &str, graph: &GraphDocument) -> Result<Vec<GraphDiagnostic>, GraphSchemaHookError> {
        let reply = self
            .editor(domain)?
            .call("graphValidate", json!({"domain": domain, "graph": graph}))?;
        Ok(serde_json::from_value(reply)?)
    }

    fn property_choices(&self, request: &GraphChoiceRequest) -> Result<Vec<GraphChoice>, GraphSchemaHookError> {
        let reply = self.editor(&request.domain)?.call(
            "graphPropertyChoices",
            json!({
                "domain": request.domain,
                "source": request.source,
                "filter": request.filter,
                "files": request.files,
            }),
        )?;
        Ok(serde_json::from_value(reply)?)
    }

    fn subgraph_descriptor(
        &self,
        domain: &str,
        subgraph: &GraphDocument,
    ) -> Result<Option<GraphSubgraphDescriptor>, GraphSchemaHookError> {
        let reply = self
            .editor(domain)?
            .call("graphSubgraphDescriptor", json!({"domain": domain, "graph": subgraph}))?;
        Ok(serde_json::from_value(reply)?)
    }

    fn context_actions(
        &self,
        graph: &GraphDocument,
        target: &GraphContextTarget,
    ) -> Result<Vec<GraphContextAction>, GraphSchemaHookError> {
        let domain = graph.domain.key.as_str();
        let reply = self.editor(domain)?.call(
            "graphContextActions",
            json!({"domain": domain, "graph": graph, "target": target}),
        )?;
        Ok(serde_json::from_value(reply)?)
    }

    fn execute_context_action(
        &self,
        graph: &GraphDocument,
        action_id: &str,
        target: &GraphContextTarget,
    ) -> Result<GraphActionOutcome, GraphSchemaHookError> {
        let domain = graph.domain.key.as_str();
        let reply = self.editor(domain)?.call(
            "graphExecuteContextAction",
            json!({"domain": domain, "graph": graph, "action": action_id, "target": target}),
        )?;
        Ok(serde_json::from_value(reply)?)
    }

    fn search_entries(
        &self,
        graph: &GraphDocument,
        query: &str,
    ) -> Result<Vec<NodeKindDescriptor>, GraphSchemaHookError> {
        let domain = graph.domain.key.as_str();
        let reply = self.editor(domain)?.call(
            "graphSearchEntries",
            json!({"domain": domain, "graph": graph, "query": query}),
        )?;
        Ok(serde_json::from_value(reply)?)
    }
}
