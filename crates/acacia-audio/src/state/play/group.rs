use super::*;

impl AudioState {
    /// Prepare every layer before submitting a single render command. Failed
    /// preparation or submission restores all game-side voice allocations.
    pub(crate) fn play_event_group(
        &mut self,
        layers: &[(&AudioClip, PlayOptions)],
        key_off: bool,
    ) -> Result<Vec<VoiceId>, AudioError> {
        if layers.is_empty() || layers.len() > crate::command::MAX_GROUP_VOICES {
            return Err(AudioError::InvalidEvent(
                "a group needs one to sixteen voices".into(),
            ));
        }
        self.reconcile_voices();
        let mut prepared = Vec::with_capacity(layers.len());
        for (clip, options) in layers {
            match self.prepare_source(StartSource::Clip(clip), options, key_off) {
                Ok(voice) => prepared.push(voice),
                Err(error) => {
                    for voice in prepared.into_iter().rev() {
                        self.voice_pool.rollback(voice.allocation);
                    }
                    return Err(error);
                }
            }
        }
        let group = crate::command::VoiceGroup {
            commands: prepared
                .iter_mut()
                .map(|voice| voice.command.take())
                .collect(),
        };
        if self.try_send(AudioCommand::PlayGroup(group)).is_err() {
            for voice in prepared.into_iter().rev() {
                self.voice_pool.rollback(voice.allocation);
            }
            return Err(AudioError::CommandQueueFull);
        }
        Ok(prepared
            .into_iter()
            .zip(layers)
            .map(|(voice, (_, options))| self.accept_voice(voice, options))
            .collect())
    }
}
