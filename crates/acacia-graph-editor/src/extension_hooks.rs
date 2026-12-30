//! The graph schemas, live adapters, and node preview providers running editor
//! extensions declare, installed into the editor session.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use acacia_editor::session::EditorSession;
use acacia_editor_host::extension_hooks::EditorExtensionHooks;
use acacia_editor_host::managed_editor::rust_editor::BoundRustEditor;
use acacia_editor_host::managed_editor::{self, ExtensionInvocations, ExtensionProvider, RustEditor};
use acacia_graph::{
    ConnectionDecision, GraphActionOutcome, GraphChoice, GraphContextAction, GraphContextTarget, GraphDiagnostic,
    GraphDocument, GraphLiveContext, GraphLiveReading, GraphLiveRecord, GraphLiveRevision, GraphLiveSnapshot,
    GraphNodePreviewAnswer, GraphNodePreviewPayload, GraphNodePreviewRequest, GraphSchema, GraphSubgraphDescriptor,
    NodeKindDescriptor,
};
use acacia_inspection::InspectionSnapshot;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::live::DynamicGraphLiveAdapter;
use crate::preview::PreviewEvaluation;
use crate::session::GraphEditing;
use crate::session::schemas::{GraphChoiceRequest, GraphConnectionProposal, GraphSchemaHookError, GraphSchemaHooks};

const HOOKS: EditorExtensionHooks = EditorExtensionHooks {
    install: install_graph_extensions,
    reset: reset_graph_extensions,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(HOOKS);
}

fn reset_graph_extensions(session: &mut EditorSession) {
    let mut graphs = session.graphs_mut();
    graphs.replace_graph_schemas(Vec::new(), None);
    graphs.clear_dynamic_live_adapters();
    graphs.clear_node_preview_providers();
}

/// Read the graph schemas, live adapters, and node preview providers every
/// running Rust and managed CoreCLR editor declares and install them into
/// `session`. Returns why any declared item could not be read.
fn install_graph_extensions(
    session: &mut EditorSession,
    invocations: &ExtensionInvocations,
    rust: &[RustEditor],
) -> Vec<String> {
    let executable: Vec<_> = rust.iter().map(RustEditor::provider).collect();
    let schema_providers: BTreeMap<String, ExtensionProvider> = invocations
        .graph_schemas(&executable)
        .map(|(domain, provider)| (domain.to_owned(), provider))
        .collect();
    let live_providers: BTreeMap<String, ExtensionProvider> = invocations
        .graph_live_adapters(&executable)
        .map(|(domain, provider)| (domain.to_owned(), provider))
        .collect();
    let preview_providers: BTreeMap<String, ExtensionProvider> = invocations
        .graph_node_preview_providers(&executable)
        .map(|(domain, provider)| (domain.to_owned(), provider))
        .collect();

    let mut raw_schemas = Vec::new();
    let mut raw_live_adapters = Vec::new();
    let mut raw_node_previews = Vec::new();
    let mut failures = Vec::new();
    let mut bound: BTreeMap<ExtensionProvider, Arc<BoundRustEditor>> = BTreeMap::new();

    for editor in rust {
        let provider = editor.provider();
        let owns_schema = schema_providers.values().any(|owner| *owner == provider);
        let owns_live = live_providers.values().any(|owner| *owner == provider);
        let owns_preview = preview_providers.values().any(|owner| *owner == provider);
        if !owns_schema && !owns_live && !owns_preview {
            continue;
        }
        let editor_handle = Arc::clone(
            bound
                .entry(provider)
                .or_insert_with(|| Arc::new(BoundRustEditor::bind(editor))),
        );

        if owns_schema {
            match decode_schemas(editor.call("graphSchemas", Value::Null).map_err(|e| e.to_string())) {
                Ok((read, reported)) => {
                    raw_schemas.extend(
                        read.into_iter()
                            .filter(|schema| schema_providers.get(schema.domain.key.as_str()) == Some(&provider)),
                    );
                    failures.extend(reported);
                }
                Err(error) => failures.push(format!("The graph schemas are unavailable: {error}")),
            }
        }

        if owns_live {
            match decode_live_adapters(editor.call("graphLiveAdapters", Value::Null).map_err(|e| e.to_string())) {
                Ok((read, reported)) => {
                    for descriptor in read {
                        if live_providers.get(descriptor.domain.as_str()) == Some(&provider) {
                            raw_live_adapters.push((descriptor, PluginBackend::Rust(Arc::clone(&editor_handle))));
                        }
                    }
                    failures.extend(reported);
                }
                Err(error) => failures.push(format!("The graph live adapters are unavailable: {error}")),
            }
        }

        if owns_preview {
            match decode_node_preview_providers(
                editor
                    .call("graphNodePreviewProviders", Value::Null)
                    .map_err(|e| e.to_string()),
            ) {
                Ok((read, reported)) => {
                    for descriptor in read {
                        if preview_providers.get(descriptor.domain.as_str()) == Some(&provider) {
                            raw_node_previews.push((descriptor, PluginBackend::Rust(Arc::clone(&editor_handle))));
                        }
                    }
                    failures.extend(reported);
                }
                Err(error) => failures.push(format!("The graph node preview providers are unavailable: {error}")),
            }
        }
    }

    let coreclr = ExtensionProvider::CoreClr;
    if schema_providers.values().any(|owner| *owner == coreclr) {
        match decode_schemas(managed_editor::call_graph("graphSchemas", Value::Null).map_err(|e| e.to_string())) {
            Ok((read, reported)) => {
                raw_schemas.extend(
                    read.into_iter()
                        .filter(|schema| schema_providers.get(schema.domain.key.as_str()) == Some(&coreclr)),
                );
                failures.extend(reported);
            }
            Err(error) => failures.push(format!("The managed graph schemas are unavailable: {error}")),
        }
    }

    if live_providers.values().any(|owner| *owner == coreclr) {
        match decode_live_adapters(
            managed_editor::call_graph("graphLiveAdapters", Value::Null).map_err(|e| e.to_string()),
        ) {
            Ok((read, reported)) => {
                for descriptor in read {
                    if live_providers.get(descriptor.domain.as_str()) == Some(&coreclr) {
                        raw_live_adapters.push((descriptor, PluginBackend::CoreClr));
                    }
                }
                failures.extend(reported);
            }
            Err(error) => failures.push(format!("The managed graph live adapters are unavailable: {error}")),
        }
    }

    if preview_providers.values().any(|owner| *owner == coreclr) {
        match decode_node_preview_providers(
            managed_editor::call_graph("graphNodePreviewProviders", Value::Null).map_err(|e| e.to_string()),
        ) {
            Ok((read, reported)) => {
                for descriptor in read {
                    if preview_providers.get(descriptor.domain.as_str()) == Some(&coreclr) {
                        raw_node_previews.push((descriptor, PluginBackend::CoreClr));
                    }
                }
                failures.extend(reported);
            }
            Err(error) => failures.push(format!(
                "The managed graph node preview providers are unavailable: {error}"
            )),
        }
    }

    let has_graph_declarations =
        !raw_schemas.is_empty() || !raw_live_adapters.is_empty() || !raw_node_previews.is_empty();
    let compiled_domains = if has_graph_declarations {
        match compiled_domains_for_session(session) {
            Ok(domains) => Some(domains),
            Err(error) => {
                failures.push(error);
                None
            }
        }
    } else {
        Some(BTreeSet::new())
    };
    let mut schemas = Vec::new();
    let mut accepted_domains = BTreeSet::new();
    let mut refused_schema_domains = BTreeSet::new();
    for schema in raw_schemas {
        let domain = schema.domain.key.to_string();
        if let Err(error) = schema.validate() {
            failures.push(format!("The graph schema of '{domain}' is invalid: {error}"));
            refused_schema_domains.insert(domain);
            continue;
        }
        let Some(compiled_domains) = compiled_domains.as_ref() else {
            refused_schema_domains.insert(domain);
            continue;
        };
        if !compiled_domains.contains(&domain) {
            failures.push(format!(
                "The graph schema of '{domain}' cannot be installed: no graph compiler is registered for this domain."
            ));
            refused_schema_domains.insert(domain);
            continue;
        }
        accepted_domains.insert(domain);
        schemas.push(schema);
    }

    let mut live_adapters: Vec<Arc<dyn DynamicGraphLiveAdapter>> = Vec::new();
    for (descriptor, backend) in raw_live_adapters {
        if refused_schema_domains.contains(&descriptor.domain) {
            continue;
        }
        let Some(compiled_domains) = compiled_domains.as_ref() else {
            continue;
        };
        if !compiled_domains.contains(&descriptor.domain) {
            failures.push(format!(
                "The graph live adapter of '{}' cannot be installed: no graph compiler is registered for this domain.",
                descriptor.domain
            ));
            continue;
        }
        live_adapters.push(Arc::new(PluginLiveAdapter {
            domain: descriptor.domain,
            inspection_domain: descriptor.inspection_domain,
            backend,
        }));
    }

    let mut node_previews: Vec<Arc<PluginNodePreviewProvider>> = Vec::new();
    for (descriptor, backend) in raw_node_previews {
        if refused_schema_domains.contains(&descriptor.domain) {
            continue;
        }
        let Some(compiled_domains) = compiled_domains.as_ref() else {
            continue;
        };
        if !compiled_domains.contains(&descriptor.domain) {
            failures.push(format!(
                "The graph node preview provider of '{}' cannot be installed: \
                 no graph compiler is registered for this domain.",
                descriptor.domain
            ));
            continue;
        }
        node_previews.push(Arc::new(PluginNodePreviewProvider {
            domain: descriptor.domain,
            backend,
        }));
    }

    let accepted_providers: BTreeMap<String, ExtensionProvider> = schema_providers
        .into_iter()
        .filter(|(domain, _)| accepted_domains.contains(domain))
        .collect();
    let hooks = (!schemas.is_empty()).then(|| {
        Box::new(ExtensionGraphSchemas {
            providers: accepted_providers,
            rust: bound,
        }) as Box<dyn GraphSchemaHooks + Send>
    });
    let mut graphs = session.graphs_mut();
    let replaced = graphs.replace_graph_schemas(schemas, hooks);
    if !replaced.is_success() {
        failures.push(replaced.message);
    }
    graphs.clear_dynamic_live_adapters();
    for adapter in live_adapters {
        graphs.register_live_adapter(adapter);
    }
    graphs.clear_node_preview_providers();
    for provider in node_previews {
        graphs.register_plugin_node_preview_provider(provider);
    }
    failures
}

fn compiled_domains_for_session(session: &EditorSession) -> Result<BTreeSet<String>, String> {
    let project_path = session.project_path();
    if project_path.is_empty() {
        return Ok(acacia_import::compiled_graph_domains(|_| true));
    }
    let enabled = acacia_editor_host::project_packages::enabled_packages_for_project(Path::new(project_path)).map_err(
        |error| {
            format!(
                "Graph extensions cannot be installed because the project packages in '{project_path}' \
                 could not be read: {error}"
            )
        },
    )?;
    let enabled: BTreeSet<&str> = enabled.iter().map(String::as_str).collect();
    Ok(acacia_import::compiled_graph_domains(|package| {
        enabled.contains(package)
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LiveAdapterEntry {
    domain: String,
    inspection_domain: String,
}

#[derive(Deserialize)]
struct NodePreviewProviderEntry {
    domain: String,
}

fn decode_schemas(reply: Result<Value, String>) -> Result<(Vec<GraphSchema>, Vec<String>), String> {
    let reply = reply?;
    let schemas = serde_json::from_value(reply["schemas"].clone()).map_err(|error| error.to_string())?;
    let failures = serde_json::from_value(reply["failures"].clone()).map_err(|error| error.to_string())?;
    Ok((schemas, failures))
}

fn decode_live_adapters(reply: Result<Value, String>) -> Result<(Vec<LiveAdapterEntry>, Vec<String>), String> {
    let reply = reply?;
    let adapters = serde_json::from_value(reply["adapters"].clone()).map_err(|error| error.to_string())?;
    let failures = serde_json::from_value(reply["failures"].clone()).map_err(|error| error.to_string())?;
    Ok((adapters, failures))
}

fn decode_node_preview_providers(
    reply: Result<Value, String>,
) -> Result<(Vec<NodePreviewProviderEntry>, Vec<String>), String> {
    let reply = reply?;
    let providers = serde_json::from_value(reply["providers"].clone()).map_err(|error| error.to_string())?;
    let failures = serde_json::from_value(reply["failures"].clone()).map_err(|error| error.to_string())?;
    Ok((providers, failures))
}

fn to_live_snapshot(snapshot: &InspectionSnapshot) -> GraphLiveSnapshot {
    GraphLiveSnapshot {
        session: snapshot.session.to_string().parse::<Uuid>().unwrap_or(Uuid::nil()),
        domain: snapshot.domain.clone(),
        frame: snapshot.frame,
        records: snapshot
            .records
            .iter()
            .map(|record| GraphLiveRecord {
                entity: record.identity.entity,
                graph_revision: record.identity.graph_revision.map(|revision| GraphLiveRevision {
                    graph: revision.graph,
                    revision: revision.revision,
                }),
                execution: record.identity.execution,
                source_node: record.identity.source_node,
                payload: record.payload.clone(),
            })
            .collect(),
    }
}

enum PluginBackend {
    Rust(Arc<BoundRustEditor>),
    CoreClr,
}

impl PluginBackend {
    fn call(&self, operation: &str, arguments: Value) -> Result<Value, String> {
        match self {
            Self::Rust(editor) => editor.call(operation, arguments).map_err(|error| error.to_string()),
            Self::CoreClr => managed_editor::call_graph(operation, arguments).map_err(|error| error.to_string()),
        }
    }
}

struct PluginLiveAdapter {
    domain: String,
    inspection_domain: String,
    backend: PluginBackend,
}

impl DynamicGraphLiveAdapter for PluginLiveAdapter {
    fn graph_domain(&self) -> &str {
        &self.domain
    }

    fn inspection_domain(&self) -> &str {
        &self.inspection_domain
    }

    fn map_snapshot(
        &self,
        context: &GraphLiveContext<'_>,
        snapshot: &InspectionSnapshot,
    ) -> Result<GraphLiveReading, String> {
        let live_snapshot = to_live_snapshot(snapshot);
        let reply = self.backend.call(
            "graphLiveMapSnapshot",
            json!({
                "domain": self.domain,
                "assetId": context.asset_id,
                "document": context.document,
                "snapshot": live_snapshot,
            }),
        )?;
        serde_json::from_value(reply).map_err(|error| error.to_string())
    }
}

#[derive(Deserialize)]
struct WireNodePreviewAnswer {
    #[serde(flatten)]
    answer: GraphNodePreviewAnswer,
    #[serde(default)]
    detail: Option<String>,
}

pub(crate) struct PluginNodePreviewProvider {
    domain: String,
    backend: PluginBackend,
}

impl PluginNodePreviewProvider {
    pub(crate) fn graph_domain(&self) -> &str {
        &self.domain
    }

    pub(crate) fn preview_with_detail(&self, request: &GraphNodePreviewRequest) -> PreviewEvaluation {
        let reply = self.backend.call(
            "graphNodePreview",
            json!({
                "domain": self.domain,
                "request": request,
            }),
        );
        match reply
            .and_then(|value| serde_json::from_value::<WireNodePreviewAnswer>(value).map_err(|error| error.to_string()))
        {
            Ok(wire) => PreviewEvaluation {
                answer: wire.answer,
                detail: wire.detail,
            },
            Err(error) => {
                let message = error
                    .lines()
                    .find(|line| !line.trim().is_empty())
                    .map(|line| line.trim().to_owned())
                    .unwrap_or_else(|| "Preview failed".to_owned());
                PreviewEvaluation {
                    answer: GraphNodePreviewAnswer {
                        node: request.node,
                        payload: GraphNodePreviewPayload::Failed { message },
                    },
                    detail: Some(error),
                }
            }
        }
    }
}

#[derive(Debug)]
struct ExtensionGraphSchemas {
    providers: BTreeMap<String, ExtensionProvider>,
    rust: BTreeMap<ExtensionProvider, Arc<BoundRustEditor>>,
}

impl ExtensionGraphSchemas {
    fn call(&self, domain: &str, operation: &str, arguments: Value) -> Result<Value, GraphSchemaHookError> {
        match self.providers.get(domain) {
            Some(ExtensionProvider::CoreClr) => Ok(managed_editor::call_graph(operation, arguments)?),
            Some(provider) => {
                let editor = self
                    .rust
                    .get(provider)
                    .ok_or_else(|| GraphSchemaHookError::DomainUnavailable {
                        domain: domain.to_owned(),
                    })?;
                Ok(editor.call(operation, arguments)?)
            }
            None => Err(GraphSchemaHookError::DomainUnavailable {
                domain: domain.to_owned(),
            }),
        }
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
        let reply = self.call(
            domain,
            "graphConnections",
            json!({"domain": domain, "graph": graph, "proposals": proposals}),
        )?;
        Ok(serde_json::from_value(reply)?)
    }

    fn validate(&self, domain: &str, graph: &GraphDocument) -> Result<Vec<GraphDiagnostic>, GraphSchemaHookError> {
        let reply = self.call(domain, "graphValidate", json!({"domain": domain, "graph": graph}))?;
        Ok(serde_json::from_value(reply)?)
    }

    fn property_choices(&self, request: &GraphChoiceRequest) -> Result<Vec<GraphChoice>, GraphSchemaHookError> {
        let reply = self.call(
            &request.domain,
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
        let reply = self.call(
            domain,
            "graphSubgraphDescriptor",
            json!({"domain": domain, "graph": subgraph}),
        )?;
        Ok(serde_json::from_value(reply)?)
    }

    fn context_actions(
        &self,
        graph: &GraphDocument,
        target: &GraphContextTarget,
    ) -> Result<Vec<GraphContextAction>, GraphSchemaHookError> {
        let domain = graph.domain.key.as_str();
        let reply = self.call(
            domain,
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
        let reply = self.call(
            domain,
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
        let reply = self.call(
            domain,
            "graphSearchEntries",
            json!({"domain": domain, "graph": graph, "query": query}),
        )?;
        Ok(serde_json::from_value(reply)?)
    }
}
