use crate::AudioState;
use crate::engine::PlayOn;
use acacia_audio_core::{AudioClip, AudioError, AudioVoiceId, RuntimeAudioClip};
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::preset::PlayPresetOptions;
use acacia_audio_source_graph::AudioSourceGraph;
use acacia_audio_voice::voice::preset::AudioPreset;
use std::sync::Arc;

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

/// Sources accepted by `Audio::play`.
pub trait AudioPlayable: crate::engine::PlayOn {}

impl AudioPlayable for AudioClip {}
impl AudioPlayable for RuntimeAudioClip {}
impl AudioPlayable for AudioSourceGraph {}
impl<T: AudioPlayable + ?Sized> AudioPlayable for Arc<T> {}

impl PlayOn for AudioClip {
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

impl PlayOn for RuntimeAudioClip {
    fn play_on(
        &self,
        audio: &mut AudioState,
        options: &AudioPlayOptions,
        preset: Option<&AudioPreset>,
    ) -> Result<AudioVoiceId, AudioError> {
        (**self).play_on(audio, options, preset)
    }
}

impl PlayOn for AudioSourceGraph {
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

impl<T: PlayOn + ?Sized> PlayOn for Arc<T> {
    fn play_on(
        &self,
        audio: &mut AudioState,
        options: &AudioPlayOptions,
        preset: Option<&AudioPreset>,
    ) -> Result<AudioVoiceId, AudioError> {
        (**self).play_on(audio, options, preset)
    }
}
