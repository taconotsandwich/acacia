//! The graph domains a plugin declares with `#[graph_schema]`. The editor
//! reads each domain's schema when the session starts, and asks its provider
//! about the connections and documents that data cannot settle.

use acacia_graph::{
    ConnectionEnd, GraphContextTarget, GraphDiagnostics, GraphDocument, GraphRegistryError, GraphSchemaProvider, PortId,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fmt, path::PathBuf};

use crate::{EditorSessionError, plugins::PluginScope, session::catch_panic};

#[doc(hidden)]
pub struct GraphSchemaFactory {
    pub domain: &'static str,
    pub plugin: &'static str,
    pub create: fn() -> Box<dyn GraphSchemaProvider>,
}

#[acacia_script_host::export::linkme::distributed_slice]
#[linkme(crate = acacia_script_host::export::linkme)]
#[doc(hidden)]
pub static EDITOR_GRAPH_SCHEMAS: [GraphSchemaFactory] = [..];

#[derive(Debug)]
enum SchemaReadError {
    DomainMismatch(String),
    Invalid(GraphRegistryError),
    Encode(serde_json::Error),
    CallbackPanicked(String),
}

impl fmt::Display for SchemaReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DomainMismatch(domain) => write!(f, "it describes the domain '{domain}'"),
            Self::Invalid(error) => fmt::Display::fmt(error, f),
            Self::Encode(error) => fmt::Display::fmt(error, f),
            Self::CallbackPanicked(panic) => f.write_str(panic),
        }
    }
}

impl std::error::Error for SchemaReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Invalid(error) => Some(error),
            Self::Encode(error) => Some(error),
            Self::DomainMismatch(_) | Self::CallbackPanicked(_) => None,
        }
    }
}

/// The schema of every admitted domain, and why any other could not be read.
pub(crate) fn schemas(plugins: &PluginScope) -> Value {
    let mut schemas = Vec::new();
    let mut failures = Vec::new();
    for factory in factories(plugins) {
        let schema = catch_panic(
            || {
                let schema = (factory.create)().schema();
                if schema.domain.key.as_str() != factory.domain {
                    return Err(SchemaReadError::DomainMismatch(schema.domain.key.to_string()));
                }
                schema.validate().map_err(SchemaReadError::Invalid)?;
                serde_json::to_value(schema).map_err(SchemaReadError::Encode)
            },
            SchemaReadError::CallbackPanicked,
        );
        match schema {
            Ok(schema) => schemas.push(schema),
            Err(error) => failures.push(format!(
                "The graph schema of '{}' is unavailable: {error}",
                factory.domain
            )),
        }
    }
    json!({ "schemas": schemas, "failures": failures })
}

/// A proposed connection, by the ports of the graph it would join.
#[derive(Deserialize)]
struct Proposal {
    output: PortId,
    input: PortId,
}

fn end(graph: &GraphDocument, port: PortId) -> Result<ConnectionEnd<'_>, EditorSessionError> {
    graph
        .port(port)
        .map(|(node, port)| ConnectionEnd { node, port })
        .ok_or_else(|| EditorSessionError::GraphPortNotFound { port: port.to_string() })
}

/// The domain's decision on each proposed connection of the graph, in order.
pub(crate) fn connections(plugins: &PluginScope, arguments: &Value) -> Result<Value, EditorSessionError> {
    let provider = provider(plugins, arguments)?;
    let graph = GraphDocument::deserialize(&arguments["graph"]).map_err(EditorSessionError::DecodeArguments)?;
    let proposals =
        Vec::<Proposal>::deserialize(&arguments["proposals"]).map_err(EditorSessionError::DecodeArguments)?;
    let decisions = proposals
        .iter()
        .map(|proposal| {
            let (output, input) = (end(&graph, proposal.output)?, end(&graph, proposal.input)?);
            catch_panic(
                || Ok(provider.connection_policy(&graph, output, input)),
                EditorSessionError::CallbackPanicked,
            )
        })
        .collect::<Result<Vec<_>, EditorSessionError>>()?;
    serde_json::to_value(decisions).map_err(EditorSessionError::EncodeResponse)
}

/// What the domain finds wrong with the document.
pub(crate) fn validate(plugins: &PluginScope, arguments: &Value) -> Result<Value, EditorSessionError> {
    let provider = provider(plugins, arguments)?;
    let graph = GraphDocument::deserialize(&arguments["graph"]).map_err(EditorSessionError::DecodeArguments)?;
    let diagnostics = catch_panic(
        || {
            let mut diagnostics = GraphDiagnostics::new();
            provider.validate(&graph, &mut diagnostics);
            Ok(diagnostics)
        },
        EditorSessionError::CallbackPanicked,
    )?;
    serde_json::to_value(diagnostics).map_err(EditorSessionError::EncodeResponse)
}

/// What a domain's editor reads from the named files for a sourced property.
pub(crate) fn property_choices(plugins: &PluginScope, arguments: &Value) -> Result<Value, EditorSessionError> {
    let provider = provider(plugins, arguments)?;
    let source = arguments["source"]
        .as_str()
        .ok_or(EditorSessionError::MissingArgument { name: "choice source" })?;
    let filter = arguments["filter"].as_str();
    let files = Vec::<PathBuf>::deserialize(&arguments["files"]).map_err(EditorSessionError::DecodeArguments)?;
    let choices = catch_panic(
        || {
            provider
                .property_choices(source, filter, &files)
                .map_err(|error| EditorSessionError::Callback(Box::new(error)))
        },
        EditorSessionError::CallbackPanicked,
    )?;
    serde_json::to_value(choices).map_err(EditorSessionError::EncodeResponse)
}

/// Subgraph interface descriptor derived by the domain provider.
pub(crate) fn subgraph_descriptor(plugins: &PluginScope, arguments: &Value) -> Result<Value, EditorSessionError> {
    let provider = provider(plugins, arguments)?;
    let graph = GraphDocument::deserialize(&arguments["graph"]).map_err(EditorSessionError::DecodeArguments)?;
    let descriptor = catch_panic(
        || Ok(provider.subgraph_descriptor(&graph)),
        EditorSessionError::CallbackPanicked,
    )?;
    serde_json::to_value(descriptor).map_err(EditorSessionError::EncodeResponse)
}

/// Context menu actions offered by the domain provider for a target.
pub(crate) fn context_actions(plugins: &PluginScope, arguments: &Value) -> Result<Value, EditorSessionError> {
    let provider = provider(plugins, arguments)?;
    let graph = GraphDocument::deserialize(&arguments["graph"]).map_err(EditorSessionError::DecodeArguments)?;
    let target = GraphContextTarget::deserialize(&arguments["target"]).map_err(EditorSessionError::DecodeArguments)?;
    let actions = catch_panic(
        || Ok(provider.context_actions(&graph, &target)),
        EditorSessionError::CallbackPanicked,
    )?;
    serde_json::to_value(actions).map_err(EditorSessionError::EncodeResponse)
}

/// Execute a domain context menu action and return its outcome.
pub(crate) fn execute_context_action(plugins: &PluginScope, arguments: &Value) -> Result<Value, EditorSessionError> {
    let provider = provider(plugins, arguments)?;
    let graph = GraphDocument::deserialize(&arguments["graph"]).map_err(EditorSessionError::DecodeArguments)?;
    let action = arguments["action"]
        .as_str()
        .ok_or(EditorSessionError::MissingArgument { name: "context action" })?;
    let target = GraphContextTarget::deserialize(&arguments["target"]).map_err(EditorSessionError::DecodeArguments)?;
    let outcome = catch_panic(
        || {
            provider
                .execute_context_action(&graph, action, &target)
                .map_err(|error| EditorSessionError::Callback(Box::new(error)))
        },
        EditorSessionError::CallbackPanicked,
    )?;
    serde_json::to_value(outcome).map_err(EditorSessionError::EncodeResponse)
}

/// Dynamic search entries offered by the domain provider for a query.
pub(crate) fn search_entries(plugins: &PluginScope, arguments: &Value) -> Result<Value, EditorSessionError> {
    let provider = provider(plugins, arguments)?;
    let graph = GraphDocument::deserialize(&arguments["graph"]).map_err(EditorSessionError::DecodeArguments)?;
    let query = arguments["query"].as_str().unwrap_or_default();
    let entries = catch_panic(
        || Ok(provider.search_entries(&graph, query)),
        EditorSessionError::CallbackPanicked,
    )?;
    serde_json::to_value(entries).map_err(EditorSessionError::EncodeResponse)
}

fn provider(plugins: &PluginScope, arguments: &Value) -> Result<Box<dyn GraphSchemaProvider>, EditorSessionError> {
    let domain = arguments["domain"]
        .as_str()
        .ok_or(EditorSessionError::MissingArgument { name: "graph domain" })?;
    let factory = factories(plugins)
        .find(|factory| factory.domain == domain)
        .ok_or_else(|| EditorSessionError::GraphSchemaNotFound {
            domain: domain.to_owned(),
        })?;
    catch_panic(|| Ok((factory.create)()), EditorSessionError::CallbackPanicked)
}

fn factories(plugins: &PluginScope) -> impl Iterator<Item = &'static GraphSchemaFactory> + '_ {
    EDITOR_GRAPH_SCHEMAS
        .iter()
        .filter(|factory| plugins.admits(factory.plugin))
}
