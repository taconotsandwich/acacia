use super::AudioState;
use acacia_audio_clock::SendTap;
use acacia_audio_core::{AudioError, BusId, VoiceId};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::mixer::topology::config::GraphLayoutInternal;
use acacia_audio_voice::voice::routing::VoiceSend;
use acacia_audio_voice::voice::routing::update_send;

impl AudioState {
    fn validate_send_voice(&self, voice: VoiceId, target: BusId) -> Result<(), AudioError> {
        if self
            .tracked_voices
            .get(&voice)
            .is_none_or(|voice| voice.monitor.read().state.is_terminal())
        {
            return Err(AudioError::InvalidParameter {
                name: "voice",
                reason: "voice is not active",
            });
        }
        acacia_audio_mixer::mixer::topology::GraphLayout::with_config(
            &self.runtime_config,
            |layout| {
                if layout.index(target).is_none() {
                    return Err(AudioError::InvalidBus(target.0.to_string()));
                }
                Ok(())
            },
        )
    }

    pub fn set_send(
        &mut self,
        voice: VoiceId,
        target: BusId,
        level: f32,
        tap: SendTap,
    ) -> Result<(), AudioError> {
        self.validate_send_voice(voice, target)?;
        let mut sends = self.tracked_voices[&voice].sends;
        let previous = acacia_audio_voice::voice::routing::send_slot(&sends, target, tap);
        let send = VoiceSend {
            bus: target,
            level,
            tap,
        };
        update_send(&mut sends, send)?;
        self.command_sink().send(AudioCommand::SetVoiceSend {
            voice_id: voice,
            send,
        })?;
        let tracked = self
            .tracked_voices
            .get_mut(&voice)
            .expect("validated voice");
        tracked.sends = sends;
        if level == 0.0
            && let Some(slot) = previous
        {
            tracked.automation[slot + 2] = Default::default();
        }
        Ok(())
    }

    pub fn send_level(
        &self,
        voice: VoiceId,
        target: BusId,
        tap: SendTap,
    ) -> Result<f32, AudioError> {
        self.validate_send_voice(voice, target)?;
        Ok(self.tracked_voices[&voice]
            .sends
            .iter()
            .flatten()
            .find(|send| send.bus == target && send.tap == tap)
            .map_or(0.0, |send| send.level))
    }

    pub fn remove_send(
        &mut self,
        voice: VoiceId,
        target: BusId,
        tap: SendTap,
    ) -> Result<(), AudioError> {
        self.set_send(voice, target, 0.0, tap)
    }
}

#[cfg(test)]
#[path = "../tests/voice_routing.rs"]
pub(crate) mod tests;
