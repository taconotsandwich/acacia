pub fn instantiate_source_graph(
    graph: &acacia_audio_source_graph::AudioSourceGraph,
    streams: Option<acacia_audio_voice::stream::restart::GraphStreamContext<'_>>,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<Box<acacia_audio_source_graph::runtime::GraphRenderer>, acacia_audio_core::AudioError> {
    crate::mixer::state::render::graph_clip::instantiate(graph, streams, memory)
}
