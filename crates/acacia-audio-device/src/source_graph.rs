pub use acacia_audio_mixer::source_graph::GraphComposition;
pub use acacia_audio_mixer::source_graph::GraphPreset;
pub use acacia_audio_mixer::source_graph::GraphReplacementState;
pub use acacia_audio_mixer::source_graph::MAX_MODAL_MODES;
pub use acacia_audio_mixer::source_graph::ModalMaterial;
pub use acacia_audio_mixer::source_graph::ModalMode;
pub use acacia_audio_mixer::source_graph::ModalOptions;

#[cfg(feature = "test-support")]
pub mod playable;

#[cfg(not(feature = "test-support"))]
mod playable;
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
pub type SourceGraphDefinition =
    acacia_audio_mixer::source_graph::definition::SourceGraphDefinition<
        crate::control_host::DeviceHost,
    >;
mod loader;
pub use loader::SourceGraphLoader;
pub type SourceGraphNode =
    acacia_audio_mixer::source_graph::definition::SourceGraphNode<crate::control_host::DeviceHost>;
pub type SourceGraphNodeKind = acacia_audio_mixer::source_graph::definition::SourceGraphNodeKind<
    crate::control_host::DeviceHost,
>;
pub use acacia_audio_mixer::source_graph::SourceGraphOptions;
pub use acacia_audio_mixer::source_graph::WindOptions;
pub use playable::AudioPlayable;
