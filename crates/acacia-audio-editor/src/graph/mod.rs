//! Audio graphs author through the shared graph pipeline: this schema gives
//! the built-in graph panel the domain's palette and diagnostics, and its routes
//! commit, undo and reload the graph source. No audio window keeps its own graph
//! document.

mod window;

use acacia_audio_mixer::{
    source_graph::authoring::AudioGraphDescriptorKeys, source_graph::authoring::AudioGraphSchema,
};
use acacia_editor_protocol::routes::api;
use acacia_editor_rs::{EditorContext, graph_schema, json};
use acacia_graph::{GraphDiagnostics, GraphDocument, GraphSchema, GraphSchemaProvider};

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

/// Create the audio graph `name` under `assets/graphs/`, select it and open it
/// in the graph panel. Returns its asset id. The creation is one undo step,
/// and undoing it takes the graph out of the project.
pub fn create_graph(name: &str) -> Result<String, String> {
    create_from(TONE_TEMPLATE, name)
}

/// [`create_graph`], starting from a blank canvas.
pub fn create_empty_graph(name: &str) -> Result<String, String> {
    create_from(EMPTY_TEMPLATE, name)
}

fn create_from(template: &str, name: &str) -> Result<String, String> {
    let route = api::AUTHORING_GRAPH_CREATE_FROM_TEMPLATE;
    let reply =
        EditorContext::current()?.invoke(route, json!({ "template": template, "name": name }))?;
    reply["assetId"]
        .as_str()
        .map(ToString::to_string)
        .ok_or_else(|| format!("Route '{route}' did not answer with an asset id: {reply}"))
}

#[cfg(test)]
#[path = "../tests/graph.rs"]
mod tests;
