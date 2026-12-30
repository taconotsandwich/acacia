use super::AudioEvents;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::{AudioBusId, AudioError};

impl AudioEvents {
    pub fn send_level(&self, event: AudioEventId, target: AudioBusId, tap: AudioSendTap) -> Result<f32, AudioError> {
        let instance = self
            .instance(event)
            .filter(|instance| !instance.is_released())
            .ok_or_else(|| acacia_audio_event_model::parameter_value::invalid("unknown or released event"))?;
        Ok(instance
            .sends
            .iter()
            .flatten()
            .find(|send| send.bus == target && send.tap == tap)
            .map_or(0.0, |send| send.level))
    }
}
