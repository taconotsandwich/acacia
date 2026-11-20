pub use acacia_audio_mixer::source_graph::authoring::AUDIO_GRAPH_COMPILER_VERSION;
pub use acacia_audio_mixer::source_graph::authoring::AUDIO_GRAPH_DOMAIN_KEY;
pub use acacia_audio_mixer::source_graph::authoring::AUDIO_GRAPH_DOMAIN_VERSION;
pub use acacia_audio_mixer::source_graph::authoring::AudioGraphCompiler;
pub use acacia_audio_mixer::source_graph::authoring::AudioGraphDescriptorKeys;
pub use acacia_audio_mixer::source_graph::authoring::AudioGraphSchema;
pub use acacia_audio_mixer::source_graph::authoring::audio_graph_domain;

#[cfg(test)]
#[path = "../tests/source_graph_authoring/mod.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "../tests/seams/source_graph/authoring/schema.rs"]
pub(crate) mod schema;
