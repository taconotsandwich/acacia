use super::*;
use acacia_audio_core::memory::vector::DspVec;
use acacia_audio_mixer::command::VoiceTransitionStorageInternal;
use acacia_audio_mixer::command::transition::ActiveVoiceInternal;
use acacia_audio_mixer::command::transition::VoiceTransitionInternal;
use acacia_audio_mixer::voice::fade::FadeInternal;
use acacia_audio_mixer::voice::pool::VoicePoolInternal;
use acacia_audio_mixer::voice::stream::StreamingVoiceConsumerInternal;
use std::sync::Arc;

impl AudioState {
    #[allow(clippy::too_many_arguments)]
    fn prepare_transition(
        &mut self,
        old: &[VoiceId],
        layers: &[(&AudioClip, impl crate::preset::PlayPresetOptions)],
        key_off: bool,
        paused: bool,
        fade: Fade,
        ducking: acacia_audio_mixer::command::DuckingRamp,
        late_policy: acacia_audio_mixer::event::TransitionLatePolicy,
        overlap: bool,
        bridge_frames: Option<u64>,
    ) -> Result<
        (
            DspVec<VoiceId>,
            Arc<acacia_audio_mixer::event::transition_status::TransitionProgress>,
        ),
        AudioError,
    > {
        let storage = self
            .tracked_voices
            .prepare_growth(layers.len(), &self.memory())?;
        let source_storage = self.tracked_audio_sources.prepare(
            layers
                .iter()
                .filter_map(|(_, options)| placement_details(options.borrow().placement).1),
            &self.memory(),
        )?;
        let source_count = old.len() + usize::from(bridge_frames.is_some());
        let command_storage = acacia_audio_mixer::command::VoiceTransition::reserve(
            layers.len(),
            source_count,
            &self.memory(),
        )?;
        let mut prepared = DspVec::default();
        let preparation = prepared.prepare_growth(layers.len(), &self.memory())?;
        let mut ids = DspVec::default();
        let results = ids.prepare_growth(layers.len(), &self.memory())?;
        prepared.commit_growth(preparation);
        ids.commit_growth(results);
        for (clip, options) in layers {
            let mut voice =
                self.prepare_source_mode(StartSource::Clip(clip), options, key_off, !overlap)?;
            voice.set_ducking(ducking);
            prepared.push_reserved(voice);
        }
        let signals = prepared.iter().filter_map(|voice| match &voice.command {
            Some(AudioCommand::PlayStream { stream, .. }) => Some(stream.priming_signal()),
            _ => None,
        });
        let start = Arc::new(
            acacia_audio_mixer::voice::group::GroupStart::new(signals, &self.memory())?
                .with_presets(
                    prepared
                        .iter()
                        .filter_map(prepare::PreparedVoice::preset_monitor),
                ),
        );
        let instrument_signals = prepared
            .last()
            .and_then(|voice| match &voice.command {
                Some(AudioCommand::PlayStream { stream, .. }) => Some(stream.priming_signal()),
                _ => None,
            })
            .into_iter();
        let rate = self.clock.sample_rate();
        let mut voices = Vec::with_capacity(prepared.len());
        for voice in &mut prepared {
            let mut voice = acacia_audio_mixer::mixer::state::ActiveVoice::from_prepared(
                voice.command.take().expect("prepared replacement"),
                rate,
            )?;
            if paused {
                voice.state = VoiceState::Paused;
            }
            voices.push(Some(voice));
        }
        let at = layers
            .iter()
            .filter_map(|(_, options)| {
                options
                    .borrow()
                    .start_at
                    .as_ref()
                    .map(acacia_audio_mixer::clock::ScheduledTime::dsp_sample)
            })
            .max()
            .unwrap_or(self.clock.current_samples());
        let progress = Arc::new(
            acacia_audio_mixer::event::transition_status::TransitionProgress::new(
                Arc::clone(&start),
                at.saturating_add(bridge_frames.unwrap_or(0)),
                &self.memory(),
            )?,
        );
        let bridge = bridge_frames
            .map(|remaining| {
                let slot = voices.len() - 1;
                Ok::<_, AudioError>(acacia_audio_mixer::command::TransitionBridge {
                    slot,
                    voice: voices[slot].as_ref().expect("prepared instrument").id,
                    start: Arc::new(
                        acacia_audio_mixer::voice::group::GroupStart::new(
                            instrument_signals,
                            &self.memory(),
                        )?
                        .with_presets(
                            prepared
                                .last()
                                .and_then(prepare::PreparedVoice::preset_monitor)
                                .into_iter(),
                        ),
                    ),
                    remaining,
                    last_sample: None,
                    running: false,
                    fading: false,
                })
            })
            .transpose()?;
        let mut sources = Vec::with_capacity(source_count);
        sources.extend_from_slice(old);
        sources.extend(bridge.as_ref().map(|bridge| bridge.voice));
        let group = acacia_audio_mixer::command::VoiceTransition::from_parts(
            voices.into_boxed_slice(),
            sources.into_boxed_slice(),
            Arc::clone(&start),
            Arc::clone(&progress),
            at,
            None,
            false,
            fade,
            late_policy,
            overlap,
            bridge,
            rate,
            false,
            command_storage,
        );
        self.try_send(AudioCommand::TransitionGroup(Box::new(group)))
            .map_err(|_| AudioError::CommandQueueFull)?;
        self.tracked_voices.commit_growth(storage);
        self.tracked_audio_sources.commit(source_storage);
        ids.extend_reserved(prepared.into_iter().map(|voice| self.accept_voice(voice)));
        Ok((ids, progress))
    }
}

pub trait AudioStateInternal: Sized {
    fn cancel_event_group(
        &mut self,
        old: impl Iterator<Item = VoiceId> + Clone,
        replacements: impl Iterator<Item = VoiceId> + Clone,
        progress: &acacia_audio_mixer::event::transition_status::TransitionProgress,
    ) -> Result<bool, AudioError>;

    #[allow(clippy::too_many_arguments)]
    fn transition_event_group(
        &mut self,
        old: &[VoiceId],
        layers: &[(&AudioClip, impl crate::preset::PlayPresetOptions)],
        key_off: bool,
        paused: bool,
        fade: Fade,
        ducking: acacia_audio_mixer::command::DuckingRamp,
        late_policy: acacia_audio_mixer::event::TransitionLatePolicy,
        overlap: bool,
        bridge_frames: Option<u64>,
    ) -> Result<
        (
            DspVec<VoiceId>,
            Arc<acacia_audio_mixer::event::transition_status::TransitionProgress>,
        ),
        AudioError,
    >;
}

impl AudioStateInternal for AudioState {
    fn cancel_event_group(
        &mut self,
        old: impl Iterator<Item = VoiceId> + Clone,
        replacements: impl Iterator<Item = VoiceId> + Clone,
        progress: &acacia_audio_mixer::event::transition_status::TransitionProgress,
    ) -> Result<bool, AudioError> {
        if !matches!(
            progress.read().0,
            acacia_audio_mixer::event::transition_status::TransitionPhase::Preparing
                | acacia_audio_mixer::event::transition_status::TransitionPhase::WaitingForData
                | acacia_audio_mixer::event::transition_status::TransitionPhase::Scheduled
        ) {
            return Ok(false);
        }
        let mut restoring = 0;
        for id in old.clone() {
            if self
                .voice_pool
                .virtual_voices
                .iter()
                .any(|voice| voice.id == id && voice.state != VoiceState::Inactive)
            {
                continue;
            }
            let Some(tracked) = self
                .tracked_voices
                .get(&id)
                .filter(|tracked| !tracked.monitor.read().state.is_terminal())
            else {
                continue;
            };
            let Some(source) = &tracked.transition_source else {
                return Err(AudioError::NoVoiceSlot);
            };
            restoring += usize::from(source.state != VoiceState::Inactive);
        }
        let releasing = self
            .voice_pool
            .virtual_voices
            .iter()
            .filter(|voice| {
                replacements.clone().any(|id| id == voice.id) && voice.state != VoiceState::Inactive
            })
            .count();
        if self.voice_pool.virtual_count().saturating_sub(releasing) + restoring
            > self.voice_pool.max_virtual_voices
        {
            return Err(AudioError::NoVoiceSlot);
        }
        self.voice_pool
            .prepare_restore(restoring.saturating_sub(releasing))?;
        // All controller ownership checks precede the atomic race with the
        // outgoing fade. Only the winner may restore these original sources.
        if !progress.try_cancel() {
            return Ok(false);
        }
        for id in replacements {
            self.voice_pool.free(id);
        }
        for id in old {
            if self
                .voice_pool
                .virtual_voices
                .iter()
                .any(|voice| voice.id == id && voice.state != VoiceState::Inactive)
            {
                continue;
            }
            if let Some(tracked) = self
                .tracked_voices
                .get_mut(&id)
                .filter(|tracked| !tracked.monitor.read().state.is_terminal())
                && let Some(source) = tracked
                    .transition_source
                    .take()
                    .filter(|source| source.state != VoiceState::Inactive)
            {
                self.voice_pool.virtual_voices.push_reserved(source);
            }
        }
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    fn transition_event_group(
        &mut self,
        old: &[VoiceId],
        layers: &[(&AudioClip, impl crate::preset::PlayPresetOptions)],
        key_off: bool,
        paused: bool,
        fade: Fade,
        ducking: acacia_audio_mixer::command::DuckingRamp,
        late_policy: acacia_audio_mixer::event::TransitionLatePolicy,
        overlap: bool,
        bridge_frames: Option<u64>,
    ) -> Result<
        (
            DspVec<VoiceId>,
            Arc<acacia_audio_mixer::event::transition_status::TransitionProgress>,
        ),
        AudioError,
    > {
        if layers.is_empty()
            || layers.len() > acacia_audio_mixer::command::MAX_GROUP_VOICES + 1
            || old.len() > acacia_audio_mixer::command::MAX_GROUP_VOICES
        {
            return Err(AudioError::InvalidEvent(
                "a transition needs one to sixteen layers and at most one transition instrument"
                    .into(),
            ));
        }
        fade.validate()?;
        self.reconcile_voices();
        let overlap = bridge_frames.is_some()
            || (overlap && fade.duration_samples(self.clock.sample_rate()) > 0);
        if overlap
            && self.voice_pool.virtual_count() + layers.len() > self.voice_pool.max_virtual_voices
        {
            return Err(AudioError::NoVoiceSlot);
        }
        let old_virtual = self.voice_pool.checkpoint()?;
        if !overlap {
            for &id in old {
                self.voice_pool.free(id);
            }
        }
        let result = self.prepare_transition(
            old,
            layers,
            key_off,
            paused,
            fade,
            ducking,
            late_policy,
            overlap,
            bridge_frames,
        );
        if result.is_err() {
            self.voice_pool.virtual_voices = old_virtual;
        } else if !overlap {
            for voice in old_virtual
                .iter()
                .filter(|voice| old.contains(&voice.id))
                .cloned()
            {
                if let Some(tracked) = self.tracked_voices.get_mut(&voice.id) {
                    tracked.transition_source.get_or_insert(voice);
                }
            }
        }
        result
    }
}
