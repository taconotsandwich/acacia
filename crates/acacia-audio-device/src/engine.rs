//! Cross-crate engine plumbing for `acacia-audio-device`.

use acacia_audio_core::{AudioError, AudioVoiceId};
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_voice::voice::preset::AudioPreset;

pub use crate::state::AudioState;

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
