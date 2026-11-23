pub mod plugin;
pub mod registry;
pub mod shared;

pub use plugin::{AudioPlugin, AudioPluginId};
pub use registry::{AudioProcessor, AudioProcessorId, AudioProcessorKind};
pub type AudioProcessorRegistry = registry::AudioProcessorRegistry<crate::ports::RuntimeHost>;
pub type AudioProcessors = shared::AudioProcessors<crate::ports::RuntimeHost>;
