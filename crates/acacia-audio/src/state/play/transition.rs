use super::*;
use std::sync::Arc;

impl AudioState {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn transition_event_group(
        &mut self,
        old: &[VoiceId],
        layers: &[(&AudioClip, PlayOptions)],
        key_off: bool,
        paused: bool,
        fade: Fade,
        ducking: crate::command::DuckingRamp,
        late_policy: crate::TransitionLatePolicy,
    ) -> Result<
        (
            Vec<VoiceId>,
            Arc<crate::event::transition_status::TransitionProgress>,
        ),
        AudioError,
    > {
        if layers.is_empty()
            || layers.len() > crate::command::MAX_GROUP_VOICES
            || old.len() > crate::command::MAX_GROUP_VOICES
        {
            return Err(AudioError::InvalidEvent(
                "a transition needs one to sixteen layers".into(),
            ));
        }
        fade.validate()?;
        self.reconcile_voices();
        let old_virtual = self.voice_pool.virtual_voices.clone();
        let old_physical = self.voice_pool.physical_slots.clone();
        for &id in old {
            self.voice_pool.free(id);
        }
        let result =
            self.prepare_transition(old, layers, key_off, paused, fade, ducking, late_policy);
        if result.is_err() {
            self.voice_pool.virtual_voices = old_virtual;
            self.voice_pool.physical_slots = old_physical;
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_transition(
        &mut self,
        old: &[VoiceId],
        layers: &[(&AudioClip, PlayOptions)],
        key_off: bool,
        paused: bool,
        fade: Fade,
        ducking: crate::command::DuckingRamp,
        late_policy: crate::TransitionLatePolicy,
    ) -> Result<
        (
            Vec<VoiceId>,
            Arc<crate::event::transition_status::TransitionProgress>,
        ),
        AudioError,
    > {
        let mut prepared = Vec::with_capacity(layers.len());
        for (clip, options) in layers {
            let mut voice =
                self.prepare_source_mode(StartSource::Clip(clip), options, key_off, true)?;
            voice.set_ducking(ducking);
            prepared.push(voice);
        }
        let signals = prepared
            .iter()
            .filter_map(|voice| match &voice.command {
                Some(AudioCommand::PlayStream { stream, .. }) => Some(stream.priming_signal()),
                _ => None,
            })
            .collect();
        let start = Arc::new(crate::voice::group::GroupStart::new(signals));
        let rate = self.clock.sample_rate();
        let mut voices = Vec::with_capacity(prepared.len());
        for voice in &mut prepared {
            let mut voice = crate::mixer::state::ActiveVoice::from_prepared(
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
                    .start_at
                    .as_ref()
                    .map(crate::ScheduledTime::dsp_sample)
            })
            .max()
            .unwrap_or(self.clock.current_samples());
        let progress = Arc::new(crate::event::transition_status::TransitionProgress::new(
            Arc::clone(&start),
            at,
        ));
        let group = crate::command::VoiceTransition {
            progress: Arc::clone(&progress),
            voices: voices.into_boxed_slice(),
            old: old.into(),
            start: Arc::clone(&start),
            at,
            fade,
            late_policy,
            fade_at: None,
            fade_ready: false,
            rate,
            stopping: false,
        };
        self.try_send(AudioCommand::TransitionGroup(Box::new(group)))
            .map_err(|_| AudioError::CommandQueueFull)?;
        let ids = prepared
            .into_iter()
            .zip(layers)
            .map(|(voice, (_, options))| self.accept_voice(voice, options))
            .collect();
        Ok((ids, progress))
    }
}
