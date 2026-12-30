#[cfg(feature = "test-support")]
pub mod playable;

#[cfg(not(feature = "test-support"))]
mod playable;

pub type AudioSourceGraphDefinition =
    acacia_audio_source_graph::definition::AudioSourceGraphDefinition<crate::control_host::DeviceHost>;
mod loader;
pub use loader::SourceGraphLoader;
pub type SourceGraphNode = acacia_audio_source_graph::definition::SourceGraphNode<crate::control_host::DeviceHost>;
pub type SourceGraphNodeKind =
    acacia_audio_source_graph::definition::SourceGraphNodeKind<crate::control_host::DeviceHost>;

pub use playable::AudioPlayable;
pub(crate) use playable::BorrowedPlayPreset;

#[cfg(test)]
#[path = "tests/source_graph_playback.rs"]
mod playback_tests;

#[cfg(test)]
#[path = "tests/source_graph_wind.rs"]
mod wind_tests;

#[cfg(test)]
#[path = "tests/source_graph_modal.rs"]
mod modal_tests;

#[cfg(test)]
#[path = "tests/source_graph_composition.rs"]
mod composition_tests;

#[cfg(all(test, feature = "graph-authoring"))]
#[path = "tests/source_graph_authoring/mod.rs"]
mod authoring_tests;
