pub use acacia_audio_mixer::processor::plugin::AudioPlugin;
pub use acacia_audio_mixer::processor::plugin::AudioPluginId;

#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
#[path = "../tests/seams/processor/plugin/native.rs"]
pub(crate) mod native;
