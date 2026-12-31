//! Cross-crate engine plumbing for `acacia-audio-device`.

#[cfg(feature = "native-scripts")]
use acacia_audio_core::AudioBusId;
use acacia_audio_core::{AudioError, AudioVoiceId};
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_voice::voice::preset::AudioPreset;

#[cfg(feature = "native-scripts")]
use crate::handles::AudioBus;
use crate::handles::AudioVoice;

pub use crate::state::AudioState;

#[cfg(feature = "native-scripts")]
pub mod access;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod sources;

/// Starts a voice on a source. The supertrait that keeps `AudioPlayable` to the
/// sources this crate knows.
pub trait PlayOn {
    fn play_on(
        &self,
        audio: &mut AudioState,
        options: &AudioPlayOptions,
        preset: Option<&AudioPreset>,
    ) -> Result<AudioVoiceId, AudioError>;
}

/// The script handle of voice `id`, for engine code that hands a script or a
/// tween a voice it plays.
pub const fn voice_handle(id: AudioVoiceId) -> AudioVoice {
    AudioVoice::of(id)
}

/// The script handle of bus `id`, for engine code that hands a script a bus.
#[cfg(feature = "native-scripts")]
pub const fn bus_handle(id: AudioBusId) -> AudioBus {
    AudioBus::of(id)
}
