//! Audio graphs author through the shared graph pipeline: this schema gives
//! the built-in graph panel the domain's palette and diagnostics, and its routes
//! commit, undo and reload the graph source. No audio window keeps its own graph
//! document.

mod window;

use std::fmt;

use acacia_audio_source_graph::authoring::{AudioGraphDescriptorKeys, AudioGraphSchema};
use acacia_editor_rs::{EditorContext, EditorContextError, graph_schema, json};
use acacia_graph::{GraphDiagnostics, GraphDocument, GraphSchema, GraphSchemaProvider};
use acacia_graph_editor::routes::api;

pub use window::AudioGraphWindow;

/// The template a new audio graph starts as.
pub const TONE_TEMPLATE: &str = AudioGraphDescriptorKeys::TEMPLATE_TONE;
/// The template of a graph that starts with nothing in it.
pub const EMPTY_TEMPLATE: &str = AudioGraphDescriptorKeys::TEMPLATE_EMPTY;

#[derive(Default)]
pub struct AudioGraphEditorSchema;

#[graph_schema("acacia.audio")]
impl GraphSchemaProvider for AudioGraphEditorSchema {
    fn schema(&self) -> GraphSchema {
        AudioGraphSchema.palette()
    }

    fn validate(&self, graph: &GraphDocument, out: &mut GraphDiagnostics) {
        AudioGraphSchema.validate(graph, out);
    }
}

/// Failure when creating an audio graph asset through the editor's graph routes.
#[derive(Debug)]
pub enum AudioGraphCreateError {
    EditorContext(EditorContextError),
    MissingAssetId {
        route: &'static str,
        reply: serde_json::Value,
    },
}

impl From<EditorContextError> for AudioGraphCreateError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
}

impl fmt::Display for AudioGraphCreateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EditorContext(source) => write!(f, "{source}"),
            Self::MissingAssetId { route, reply } => {
                write!(f, "Route '{route}' did not answer with an asset id: {reply}")
            }
        }
    }
}

impl std::error::Error for AudioGraphCreateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorContext(source) => Some(source),
            Self::MissingAssetId { .. } => None,
        }
    }
}

/// Create the audio graph `name` under `assets/graphs/`, select it and open it
/// in the graph panel. Returns its asset id. The creation is one undo step,
/// and undoing it takes the graph out of the project.
pub fn create_graph(name: &str) -> Result<String, AudioGraphCreateError> {
    create_from(TONE_TEMPLATE, name)
}

/// [`create_graph`], starting from a blank canvas.
pub fn create_empty_graph(name: &str) -> Result<String, AudioGraphCreateError> {
    create_from(EMPTY_TEMPLATE, name)
}

fn create_from(template: &str, name: &str) -> Result<String, AudioGraphCreateError> {
    let route = api::EDITOR_SESSION_GRAPH_CREATE_FROM_TEMPLATE;
    let reply = EditorContext::current()?.invoke(route, json!({ "template": template, "name": name }))?;
    reply["assetId"]
        .as_str()
        .map(ToString::to_string)
        .ok_or(AudioGraphCreateError::MissingAssetId { route, reply })
}

#[cfg(test)]
#[path = "../tests/graph.rs"]
mod tests;
