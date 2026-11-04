//! Audio graphs author through the shared graph pipeline: this schema gives
//! the built-in graph panel the domain's nodes, and its routes commit, undo and
//! reload the graph source. No audio window keeps its own graph document.

use acacia_audio::source_graph::authoring::{AudioGraphDescriptorKeys, AudioGraphSchema};
use acacia_editor_protocol::routes::api;
use acacia_editor_rs::{EditorContext, graph_schema, json};
use acacia_graph::{GraphSchema, GraphSchemaProvider};

/// The template a new audio graph starts as.
pub const TONE_TEMPLATE: &str = AudioGraphDescriptorKeys::TEMPLATE_TONE;

#[derive(Default)]
pub struct AudioGraphEditorSchema;

#[graph_schema("acacia.audio")]
impl GraphSchemaProvider for AudioGraphEditorSchema {
    fn schema(&self) -> GraphSchema {
        AudioGraphSchema.schema()
    }
}

/// Create the audio graph `name` under `assets/graphs/`, select it and open it
/// in the graph panel. Returns its asset id. Creating a graph records no undo
/// step: the host's graph creation does not journal one.
pub fn create_graph(name: &str) -> Result<String, String> {
    let route = api::AUTHORING_GRAPH_CREATE_FROM_TEMPLATE;
    let reply = EditorContext::current()?
        .invoke(route, json!({ "template": TONE_TEMPLATE, "name": name }))?;
    reply["assetId"]
        .as_str()
        .map(ToString::to_string)
        .ok_or_else(|| format!("Route '{route}' did not answer with an asset id: {reply}"))
}
