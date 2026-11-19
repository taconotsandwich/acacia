//! The Audio Graph domain of the shared graph pipeline: authored
//! `type = "Graph"` sources compile to `SourceGraphDefinition`, the same asset
//! the programmatic API builds.

mod compiler;
mod keys;
mod lower;
mod schema;

pub use compiler::AudioGraphCompiler;
pub use keys::{
    AUDIO_GRAPH_COMPILER_VERSION, AUDIO_GRAPH_DOMAIN_KEY, AUDIO_GRAPH_DOMAIN_VERSION,
    AudioGraphDescriptorKeys, audio_graph_domain,
};
pub use schema::AudioGraphSchema;

#[cfg(test)]
#[path = "../../tests/source_graph_authoring/mod.rs"]
mod tests;
