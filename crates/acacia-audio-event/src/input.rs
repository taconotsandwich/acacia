pub use acacia_audio_device::AudioInput;
pub use acacia_audio_device::AudioInputDiagnostics;
pub use acacia_audio_device::AudioInputDriftOptions;
pub use acacia_audio_device::AudioInputDriftStatus;
pub use acacia_audio_device::AudioInputFormat;
pub use acacia_audio_device::AudioInputInspection;
pub use acacia_audio_device::AudioInputMonitorOptions;
pub use acacia_audio_device::AudioInputOptions;
pub use acacia_audio_device::AudioInputPermission;
pub use acacia_audio_device::AudioInputPosition;
pub use acacia_audio_device::AudioInputProcessingCapabilities;
pub use acacia_audio_device::AudioInputProcessingMode;
pub use acacia_audio_device::AudioInputProcessingOptions;
pub use acacia_audio_device::AudioInputProcessingState;
pub use acacia_audio_device::AudioInputProcessingStatus;
pub use acacia_audio_device::AudioInputSession;
pub use acacia_audio_device::AudioInputSessionId;
pub use acacia_audio_device::AudioInputSessionInspection;
pub use acacia_audio_device::AudioPcmRead;
pub use acacia_audio_device::AudioTimestampSource;
#[cfg(all(not(test), target_os = "android"))]
pub use acacia_audio_device::set_android_activity;
#[cfg(test)]
#[cfg(all(target_os = "android", not(test)))]
#[path = "tests/device_seams/input/android.rs"]
mod android;
#[cfg(test)]
#[cfg(target_os = "ios")]
#[path = "tests/device_seams/input/ios.rs"]
pub(crate) mod ios;
#[cfg(test)]
#[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "android"), test)))]
#[path = "tests/device_seams/input/native.rs"]
mod native;
#[cfg(test)]
#[path = "tests/device_seams/input/permission.rs"]
mod permission;
#[cfg(test)]
#[path = "tests/device_seams/input/processing.rs"]
pub(crate) mod processing;
#[cfg(test)]
#[path = "tests/device_seams/input/ring.rs"]
pub(crate) mod ring;

#[path = "tests/input/mod.rs"]
#[cfg(test)]
mod tests;

#[cfg(all(test, feature = "ffi"))]
pub(crate) use acacia_audio_mixer::input::DeviceFormat;
