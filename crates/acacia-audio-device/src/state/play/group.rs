use super::*;
use acacia_audio_core::memory::vector::DspVec;
use acacia_audio_mixer::command::VoiceGroupInternal;
use acacia_audio_mixer::command::VoiceGroupStorageInternal;
use acacia_audio_voice::voice::pool::VoicePoolInternal;
use acacia_audio_voice::voice::stream::StreamingVoiceConsumerInternal;
use std::sync::Arc;

impl AudioState {}

pub trait AudioStateInternal: Sized {
    /// Prepare every layer before submitting a single render command. Failed
    /// preparation or submission restores all game-side voice allocations.
    fn play_event_group(
        &mut self,
        layers: &[(&AudioClip, impl crate::preset::PlayPresetOptions)],
        key_off: bool,
        ducking: acacia_audio_mixer::command::DuckingRamp,
    ) -> Result<
        (
            DspVec<VoiceId>,
            Arc<acacia_audio_voice::voice::group::GroupStart>,
        ),
        AudioError,
    >;
}

impl AudioStateInternal for AudioState {
    /// Prepare every layer before submitting a single render command. Failed
    /// preparation or submission restores all game-side voice allocations.
    fn play_event_group(
        &mut self,
        layers: &[(&AudioClip, impl crate::preset::PlayPresetOptions)],
        key_off: bool,
        ducking: acacia_audio_mixer::command::DuckingRamp,
    ) -> Result<
        (
            DspVec<VoiceId>,
            Arc<acacia_audio_voice::voice::group::GroupStart>,
        ),
        AudioError,
    > {
        if layers.is_empty() || layers.len() > acacia_audio_voice::voice::group::MAX_GROUP_VOICES {
            return Err(AudioError::InvalidEvent(
                "a group needs one to sixteen voices".into(),
            ));
        }
        self.reconcile_voices();
        let storage = self
            .tracked_voices
            .prepare_growth(layers.len(), &self.memory())?;
        let sources = self.tracked_audio_sources.prepare(
            layers
                .iter()
                .filter_map(|(_, options)| placement_details(options.borrow().placement).1),
            &self.memory(),
        )?;
        let commands_storage =
            acacia_audio_mixer::command::VoiceGroup::reserve(layers.len(), &self.memory())?;
        let start =
            acacia_audio_voice::voice::group::GroupStart::new(std::iter::empty(), &self.memory())?;
        let mut prepared = DspVec::default();
        let preparation = prepared.prepare_growth(layers.len(), &self.memory())?;
        let mut voices = DspVec::default();
        let results = voices.prepare_growth(layers.len(), &self.memory())?;
        prepared.commit_growth(preparation);
        voices.commit_growth(results);
        for (clip, options) in layers {
            match self.prepare_source(StartSource::Clip(clip), options, key_off) {
                Ok(mut voice) => {
                    voice.set_ducking(ducking);
                    prepared.push_reserved(voice);
                }
                Err(error) => {
                    for voice in prepared.into_iter().rev() {
                        self.voice_pool.rollback(voice.allocation);
                    }
                    return Err(error);
                }
            }
        }
        let signals = prepared.iter().filter_map(|voice| match &voice.command {
            Some(AudioCommand::PlayStream { stream, .. }) => Some(stream.priming_signal()),
            _ => None,
        });
        let start = Arc::new(
            start.with_producers(signals).with_presets(
                prepared
                    .iter()
                    .filter_map(prepare::PreparedVoice::preset_monitor),
            ),
        );
        let group = acacia_audio_mixer::command::VoiceGroup::from_parts(
            prepared
                .iter_mut()
                .map(|voice| voice.command.take())
                .collect(),
            Arc::clone(&start),
            commands_storage,
        );
        if self.try_send(AudioCommand::PlayGroup(group)).is_err() {
            for voice in prepared.into_iter().rev() {
                self.voice_pool.rollback(voice.allocation);
            }
            return Err(AudioError::CommandQueueFull);
        }
        self.tracked_voices.commit_growth(storage);
        self.tracked_audio_sources.commit(sources);
        voices.extend_reserved(prepared.into_iter().map(|voice| self.accept_voice(voice)));
        Ok((voices, start))
    }
}
