pub use acacia_audio_dsp::processor::{NativeDspFactory, NativeSpatializerFactory, sdk};

pub use acacia_audio_mixer::processor::plugin::{AudioPlugin, AudioPluginId};

#[cfg(feature = "test-support")]
pub mod registry;

#[cfg(not(feature = "test-support"))]
mod registry;
pub use registry::{AudioProcessor, AudioProcessorId, AudioProcessorKind, AudioProcessorRegistry};

#[cfg(feature = "test-support")]
pub mod shared;

#[cfg(not(feature = "test-support"))]
mod shared;
pub use shared::AudioProcessors;

#[cfg(all(target_arch = "wasm32", feature = "ffi"))]
#[cfg(feature = "test-support")]
pub mod web;

#[cfg(all(target_arch = "wasm32", feature = "ffi"))]
#[cfg(not(feature = "test-support"))]
pub(crate) mod web;

#[cfg(test)]
#[allow(dead_code, unused_imports)]
#[path = "../../../acacia-audio-dsp/src/tests/processor/fixture_control.rs"]
pub(crate) mod test_fixture;

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
#[path = "../tests/processor/plugin.rs"]
mod plugin_tests;
