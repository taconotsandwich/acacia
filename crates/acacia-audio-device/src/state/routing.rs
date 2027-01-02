use super::AudioState;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioError, AudioVoiceId};
use acacia_audio_mixer::mixer::topology::config::GraphLayoutInternal;

impl AudioState {
    fn validate_send_voice(&self, voice: AudioVoiceId, target: AudioBusId) -> Result<(), AudioError> {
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
        acacia_audio_mixer::mixer::topology::GraphLayout::with_config(&self.runtime_config, |layout| {
            if layout.index(target).is_none() {
                return Err(AudioError::InvalidBus(target.raw().to_string()));
            }
            Ok(())
        })
    }

    pub fn send_level(&self, voice: AudioVoiceId, target: AudioBusId, tap: AudioSendTap) -> Result<f32, AudioError> {
        self.validate_send_voice(voice, target)?;
        Ok(self.tracked_voices[&voice]
            .sends
            .iter()
            .flatten()
            .find(|send| send.bus == target && send.tap == tap)
            .map_or(0.0, |send| send.level))
    }
}

#[cfg(test)]
#[path = "../tests/voice_routing.rs"]
pub(crate) mod tests;
