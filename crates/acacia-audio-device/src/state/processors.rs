use super::AudioState;
use crate::processor::AudioProcessors;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::processor::shared::AudioProcessorsInternal;

impl AudioState {
    pub fn processors(&self) -> Result<&AudioProcessors, AudioError> {
        AudioProcessors::get_or_prepare(&self.processors, &self.memory())
    }
}

impl AudioState {
    pub(crate) fn bind_processors(&self, processors: &AudioProcessors) -> Result<(), AudioError> {
        let _ = self.processors.set(processors.clone());
        if self
            .processors
            .get()
            .is_some_and(|current| current.is_same(processors))
        {
            Ok(())
        } else {
            Err(AudioError::InvalidParameter {
                name: "audio processors",
                reason: "the runtime already uses a different processor registry",
            })
        }
    }
}
