pub use acacia_audio_device::AUDIO_OUTPUT_PROBE_SAMPLE_RATE;
pub use acacia_audio_device::AudioOutputFormat;
pub use acacia_audio_device::AudioOutputMode;
pub use acacia_audio_device::AudioOutputStream;
pub use acacia_audio_device::audio_has_error;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub use acacia_audio_device::probe_default_audio_output_device;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub use acacia_audio_device::probe_default_audio_output_device;
#[cfg(test)]
#[path = "tests/device_seams/output/device.rs"]
mod device;
#[cfg(test)]
#[cfg(any(target_os = "macos", target_os = "ios"))]
#[path = "tests/device_seams/output/phase.rs"]
pub(crate) mod phase;
#[cfg(test)]
#[path = "tests/device_seams/output/prepared.rs"]
mod prepared;
#[cfg(test)]
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[path = "tests/device_seams/output/web_stream.rs"]
mod web_stream;
