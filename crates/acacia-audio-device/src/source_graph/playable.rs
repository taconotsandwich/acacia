use crate::AudioState;
use acacia_audio_core::{AudioClip, AudioError, AudioVoiceId};
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_source_graph::AudioSourceGraph;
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

/// Sources accepted by `AudioState::play`.
pub trait AudioPlayable: sealed::Sealed {
    #[doc(hidden)]
    fn play_on(&self, audio: &mut AudioState, options: &AudioPlayOptions) -> Result<AudioVoiceId, AudioError>;
}

impl AudioPlayable for AudioClip {
    fn play_on(&self, audio: &mut AudioState, options: &AudioPlayOptions) -> Result<AudioVoiceId, AudioError> {
        audio.play_source(crate::state::oscillator::StartSource::Clip(self), options)
    }
}

impl AudioPlayable for AudioSourceGraph {
    fn play_on(&self, audio: &mut AudioState, options: &AudioPlayOptions) -> Result<AudioVoiceId, AudioError> {
        audio.play_source(crate::state::oscillator::StartSource::Graph(self), options)
    }
}

impl<T: AudioPlayable + ?Sized> AudioPlayable for Arc<T> {
    fn play_on(&self, audio: &mut AudioState, options: &AudioPlayOptions) -> Result<AudioVoiceId, AudioError> {
        (**self).play_on(audio, options)
    }
}
