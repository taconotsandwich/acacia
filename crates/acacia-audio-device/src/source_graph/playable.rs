use crate::AudioState;
use acacia_audio_core::{AudioClip, AudioError, AudioVoiceId};
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::preset::PlayPresetOptions;
use acacia_audio_source_graph::AudioSourceGraph;
use acacia_audio_voice::voice::preset::AudioPreset;
use std::sync::Arc;

#[cfg(feature = "test-support")]
pub mod sealed {
    pub trait Sealed {}
    impl Sealed for acacia_audio_core::AudioClip {}
    impl Sealed for super::AudioSourceGraph {}
    impl<T: super::AudioPlayable + ?Sized> Sealed for std::sync::Arc<T> {}
}

#[cfg(not(feature = "test-support"))]
mod sealed {
    pub trait Sealed {}
    impl Sealed for acacia_audio_core::AudioClip {}
    impl Sealed for super::AudioSourceGraph {}
    impl<T: super::AudioPlayable + ?Sized> Sealed for std::sync::Arc<T> {}
}

pub(crate) struct BorrowedPlayPreset<'a> {
    pub(crate) options: &'a AudioPlayOptions,
    pub(crate) preset: Option<&'a AudioPreset>,
}

impl std::borrow::Borrow<AudioPlayOptions> for BorrowedPlayPreset<'_> {
    fn borrow(&self) -> &AudioPlayOptions {
        self.options
    }
}

impl PlayPresetOptions for BorrowedPlayPreset<'_> {
    fn preset(&self) -> Option<&AudioPreset> {
        self.preset
    }
}

/// Sources accepted by `AudioState::play`.
pub trait AudioPlayable: sealed::Sealed {
    #[doc(hidden)]
    fn play_on(
        &self,
        audio: &mut AudioState,
        options: &AudioPlayOptions,
        preset: Option<&AudioPreset>,
    ) -> Result<AudioVoiceId, AudioError>;
}

impl AudioPlayable for AudioClip {
    fn play_on(
        &self,
        audio: &mut AudioState,
        options: &AudioPlayOptions,
        preset: Option<&AudioPreset>,
    ) -> Result<AudioVoiceId, AudioError> {
        audio.play_source(
            crate::state::oscillator::StartSource::Clip(self),
            &BorrowedPlayPreset { options, preset },
        )
    }
}

impl AudioPlayable for AudioSourceGraph {
    fn play_on(
        &self,
        audio: &mut AudioState,
        options: &AudioPlayOptions,
        preset: Option<&AudioPreset>,
    ) -> Result<AudioVoiceId, AudioError> {
        audio.play_source(
            crate::state::oscillator::StartSource::Graph(self),
            &BorrowedPlayPreset { options, preset },
        )
    }
}

impl<T: AudioPlayable + ?Sized> AudioPlayable for Arc<T> {
    fn play_on(
        &self,
        audio: &mut AudioState,
        options: &AudioPlayOptions,
        preset: Option<&AudioPreset>,
    ) -> Result<AudioVoiceId, AudioError> {
        (**self).play_on(audio, options, preset)
    }
}
