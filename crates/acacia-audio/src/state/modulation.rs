use super::AudioState;
use crate::{AudioCommand, AudioError, MAX_VOLUME_MODULATORS, VoiceId, VolumeModulator};

fn validate_slot(slot: usize) -> Result<(), AudioError> {
    if slot < MAX_VOLUME_MODULATORS {
        Ok(())
    } else {
        Err(AudioError::InvalidParameter {
            name: "modulator slot",
            reason: "must be in 0..8",
        })
    }
}

impl AudioState {
    pub fn volume_modulator(
        &self,
        voice: VoiceId,
        slot: usize,
    ) -> Result<Option<VolumeModulator>, AudioError> {
        validate_slot(slot)?;
        Ok(self.tracked(voice)?.volume_modulators[slot])
    }

    /// Install or clear a sample-rate gain modulator. Installation restarts its
    /// phase; voice or bus pause freezes it, while seek and looping do not.
    /// Schedule the voice in the future to install slots before its first sample.
    pub fn set_volume_modulator(
        &mut self,
        voice: VoiceId,
        slot: usize,
        modulator: Option<VolumeModulator>,
    ) -> Result<(), AudioError> {
        validate_slot(slot)?;
        self.tracked(voice)?;
        if let Some(modulator) = modulator {
            modulator.validate()?;
        }
        self.send_control(AudioCommand::SetVoiceVolumeModulator {
            voice_id: voice,
            slot,
            modulator,
        })?;
        self.tracked_voices
            .get_mut(&voice)
            .expect("validated voice")
            .volume_modulators[slot] = modulator;
        Ok(())
    }
}
