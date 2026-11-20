use super::AudioState;
use crate::processor::AudioProcessors;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::processor::shared::AudioProcessorsInternal;

impl AudioState {
    pub fn processors(&self) -> Result<&AudioProcessors, AudioError> {
        if self.processors.get().is_none() {
            // Prepare before publishing. Concurrent callers may prepare a second
            // owner, which is released if another caller initialized first.
            let processors = AudioProcessors::new(&self.memory())?;
            let _ = self.processors.set(processors);
        }
        Ok(self
            .processors
            .get()
            .expect("processor registry initialized"))
    }
}

pub trait AudioStateInternal: Sized {
    fn bind_processors(&self, processors: &AudioProcessors) -> Result<(), AudioError>;
}

impl AudioStateInternal for AudioState {
    fn bind_processors(&self, processors: &AudioProcessors) -> Result<(), AudioError> {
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
