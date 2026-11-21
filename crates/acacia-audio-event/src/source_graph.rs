#[cfg(feature = "graph-authoring")]
pub mod authoring;
pub use acacia_audio_mixer::source_graph::GraphComposition;
pub use acacia_audio_mixer::source_graph::GraphPreset;
pub use acacia_audio_mixer::source_graph::GraphReplacementState;
pub use acacia_audio_mixer::source_graph::MAX_MODAL_MODES;
pub use acacia_audio_mixer::source_graph::ModalMaterial;
pub use acacia_audio_mixer::source_graph::ModalMode;
pub use acacia_audio_mixer::source_graph::ModalOptions;
pub mod runtime;
pub use acacia_audio_device::AudioPlayable;
pub use acacia_audio_device::source_graph::SourceGraphDefinition;
pub use acacia_audio_device::source_graph::SourceGraphLoader;
pub use acacia_audio_device::source_graph::SourceGraphNode;
pub use acacia_audio_device::source_graph::SourceGraphNodeKind;
pub use acacia_audio_mixer::source_graph::GraphConnection;
pub use acacia_audio_mixer::source_graph::GraphError;
pub use acacia_audio_mixer::source_graph::GraphInterfacePin;
pub use acacia_audio_mixer::source_graph::GraphLayout;
pub use acacia_audio_mixer::source_graph::GraphMath;
pub use acacia_audio_mixer::source_graph::GraphNodeLayout;
pub use acacia_audio_mixer::source_graph::GraphNodePin;
pub use acacia_audio_mixer::source_graph::GraphOutput;
pub use acacia_audio_mixer::source_graph::GraphPin;
pub use acacia_audio_mixer::source_graph::GraphSignal;
pub use acacia_audio_mixer::source_graph::GraphValue;
pub use acacia_audio_mixer::source_graph::MAX_GRAPH_CONNECTIONS;
pub use acacia_audio_mixer::source_graph::MAX_GRAPH_DELAY_SAMPLES;
pub use acacia_audio_mixer::source_graph::MAX_GRAPH_INTERFACE_PINS;
pub use acacia_audio_mixer::source_graph::MAX_GRAPH_NODES;
pub use acacia_audio_mixer::source_graph::SourceGraph;
pub use acacia_audio_mixer::source_graph::SourceGraphOptions;
pub use acacia_audio_mixer::source_graph::WindOptions;

#[cfg(test)]
#[path = "tests/source_graph_playback.rs"]
pub(crate) mod playback_tests;

#[cfg(test)]
#[path = "tests/seams/source_graph/wind.rs"]
pub(crate) mod wind;

#[cfg(test)]
#[path = "tests/seams/source_graph/modal.rs"]
pub(crate) mod modal;

#[cfg(test)]
#[path = "tests/seams/source_graph/composition.rs"]
pub(crate) mod composition;
