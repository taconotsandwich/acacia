pub use acacia_audio_device::AudioClock;
pub use acacia_audio_device::AudioSourceDomain;
pub use acacia_audio_device::AudioSourceKey;
pub use acacia_audio_device::AudioSourceTracking;
pub use acacia_audio_device::AudioState;
pub use acacia_audio_device::Placement;
pub use acacia_audio_device::PlayOptions;
pub use acacia_audio_device::state::AUDIO_MIN_VELOCITY_DT;
pub use acacia_audio_device::state::AUDIO_TELEPORT_THRESHOLD;
pub use acacia_audio_device::state::AudioSourceVelocityCache;
pub use acacia_audio_device::state::velocity_from_delta;
#[cfg(test)]
#[path = "tests/device_seams/state/effects.rs"]
mod effects;
#[cfg(test)]
#[path = "tests/device_seams/state/modulation.rs"]
mod modulation;
pub(crate) mod output;
#[cfg(test)]
#[path = "tests/device_seams/state/play.rs"]
mod play;
#[cfg(test)]
#[path = "tests/device_seams/state/preset.rs"]
mod preset;
#[cfg(test)]
#[path = "tests/device_seams/state/spatial.rs"]
mod spatial;

#[cfg(test)]
pub(crate) use acacia_audio_device::state::stream::StreamPlay;
#[cfg(test)]
pub(crate) use acacia_audio_mixer::state::RuntimeAudioCommand;
