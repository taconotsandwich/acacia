use super::AudioState;
use crate::{AudioCommand, AudioError, MAX_MODULATORS, Modulator, VoiceId};

fn validate_slot(slot: usize) -> Result<(), AudioError> {
    if slot < MAX_MODULATORS {
        Ok(())
    } else {
        Err(AudioError::InvalidParameter {
            name: "modulator slot",
            reason: "must be in 0..8",
        })
    }
}

impl AudioState {
    /// Fixed key-signal delay used by sidechain modulators, in DSP samples.
    pub fn modulation_latency_frames(&self) -> usize {
        self.effect_format().0.max_frames
    }

    pub fn modulator(&self, voice: VoiceId, slot: usize) -> Result<Option<Modulator>, AudioError> {
        validate_slot(slot)?;
        Ok(self.tracked(voice)?.modulators[slot])
    }

    /// Install or clear a sample-rate modulator. Installation restarts its
    /// phase; voice or bus pause freezes it, while seek and looping do not.
    /// Schedule the voice in the future to install slots before its first sample.
    pub fn set_modulator(
        &mut self,
        voice: VoiceId,
        slot: usize,
        modulator: Option<Modulator>,
    ) -> Result<(), AudioError> {
        validate_slot(slot)?;
        self.tracked(voice)?;
        if let Some(modulator) = modulator {
            modulator.validate()?;
        }
        self.send_control(AudioCommand::SetVoiceModulator {
            voice_id: voice,
            slot,
            modulator,
        })?;
        self.tracked_voices
            .get_mut(&voice)
            .expect("validated voice")
            .modulators[slot] = modulator;
        Ok(())
    }
}
