pub mod plugin;
pub mod registry;
pub mod shared;

pub use plugin::{AudioPlugin, AudioPluginId};
pub use registry::{AudioProcessor, AudioProcessorId, AudioProcessorKind};
pub type AudioProcessorRegistry = registry::AudioProcessorRegistry<crate::host::MixerHost>;
pub type AudioProcessors = shared::AudioProcessors<crate::host::MixerHost>;
