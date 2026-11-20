pub use acacia_audio_dsp::processor::{NativeDspFactory, NativeSpatializerFactory, sdk};
mod plugin;
pub use acacia_audio_device::processor::AudioProcessorRegistry;
pub use acacia_audio_mixer::processor::registry::{
    AudioProcessor, AudioProcessorId, AudioProcessorKind,
};
pub use plugin::{AudioPlugin, AudioPluginId};
mod shared;
pub use shared::AudioProcessors;
#[cfg(test)]
#[allow(dead_code, unused_imports)]
#[path = "../../../acacia-audio-dsp/src/tests/processor/fixture_control.rs"]
pub(crate) mod test_fixture;

#[path = "../tests/processor_control.rs"]
#[cfg(test)]
pub(crate) mod tests;
