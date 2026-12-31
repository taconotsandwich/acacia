//! Engine-facing audio traits and plumbing that sit outside the game script API.

pub use acacia_audio_device::engine::AudioState;
pub use acacia_audio_effects::AudioEffectProcessor;
#[cfg(feature = "native-scripts")]
pub use acacia_audio_event::engine::AudioMarkerCrossed;
