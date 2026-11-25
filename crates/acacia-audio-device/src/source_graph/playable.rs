use crate::AudioState;
use acacia_audio_core::{AudioClip, AudioError, VoiceId};
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_source_graph::SourceGraph;
use std::sync::Arc;

#[cfg(feature = "test-support")]
pub mod sealed {
    pub trait Sealed {}
    impl Sealed for acacia_audio_core::AudioClip {}
    impl Sealed for super::SourceGraph {}
    impl<T: super::AudioPlayable + ?Sized> Sealed for std::sync::Arc<T> {}
}

#[cfg(not(feature = "test-support"))]
mod sealed {
    pub trait Sealed {}
    impl Sealed for acacia_audio_core::AudioClip {}
    impl Sealed for super::SourceGraph {}
    impl<T: super::AudioPlayable + ?Sized> Sealed for std::sync::Arc<T> {}
}

/// Sources accepted by `AudioState::play`.
pub trait AudioPlayable: sealed::Sealed {
    #[doc(hidden)]
    fn play_on(&self, audio: &mut AudioState, options: &PlayOptions)
    -> Result<VoiceId, AudioError>;
}

impl AudioPlayable for AudioClip {
    fn play_on(
        &self,
        audio: &mut AudioState,
        options: &PlayOptions,
    ) -> Result<VoiceId, AudioError> {
        audio.play_source(crate::state::oscillator::StartSource::Clip(self), options)
    }
}

impl AudioPlayable for SourceGraph {
    fn play_on(
        &self,
        audio: &mut AudioState,
        options: &PlayOptions,
    ) -> Result<VoiceId, AudioError> {
        audio.play_source(crate::state::oscillator::StartSource::Graph(self), options)
    }
}

impl<T: AudioPlayable + ?Sized> AudioPlayable for Arc<T> {
    fn play_on(
        &self,
        audio: &mut AudioState,
        options: &PlayOptions,
    ) -> Result<VoiceId, AudioError> {
        (**self).play_on(audio, options)
    }
}
