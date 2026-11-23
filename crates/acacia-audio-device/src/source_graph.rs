#[cfg(feature = "test-support")]
pub mod playable;

#[cfg(not(feature = "test-support"))]
mod playable;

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

pub use playable::AudioPlayable;
