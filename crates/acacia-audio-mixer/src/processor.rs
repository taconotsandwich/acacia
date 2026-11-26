pub mod plugin;
pub mod registry;
pub mod shared;

pub use plugin::{AudioPlugin, AudioPluginId};
pub use registry::{AudioProcessor, AudioProcessorId, AudioProcessorKind};
pub type AudioProcessorRegistry =
    registry::AudioProcessorRegistry<acacia_audio_source_graph::MixerHost>;
pub type AudioProcessors = shared::AudioProcessors<acacia_audio_source_graph::MixerHost>;
