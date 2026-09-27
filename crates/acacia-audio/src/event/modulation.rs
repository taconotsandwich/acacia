use super::{AudioEventId, AudioEvents};
use crate::{AudioError, MAX_VOLUME_MODULATORS, VolumeModulator};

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

impl AudioEvents {
    /// Read an event's desired gain modulator. Changes reach every live voice
    /// during event updates; a full command queue is retried on the next update.
    pub fn volume_modulator(
        &self,
        event: AudioEventId,
        slot: usize,
    ) -> Result<Option<VolumeModulator>, AudioError> {
        validate_slot(slot)?;
        let instance = self
            .instance(event)
            .filter(|instance| !instance.is_released())
            .ok_or_else(|| super::parameter_value::invalid("unknown or released event"))?;
        Ok(instance.volume_modulators[slot])
    }

    /// Configure a slot on current and future voices of this instance. Settings
    /// survive stop/start; each new voice begins at the configured phase.
    pub fn set_volume_modulator(
        &mut self,
        event: AudioEventId,
        slot: usize,
        modulator: Option<VolumeModulator>,
    ) -> Result<(), AudioError> {
        validate_slot(slot)?;
        if let Some(modulator) = modulator {
            modulator.validate()?;
        }
        self.instance_mut(event)?.volume_modulators[slot] = modulator;
        Ok(())
    }
}
