use super::{AudioEventId, AudioEvents};
use crate::voice::modulation::control::{ModulatorSlot, invalid_handle, validate_slot};
use crate::{AudioError, Modulator, ModulatorHandle, ModulatorOwner};

impl AudioEvents {
    /// Find an event's desired modulator. Changes reach every live voice
    /// during event updates; a full command queue is retried on the next update.
    pub fn modulator_handle(
        &self,
        event: AudioEventId,
        slot: usize,
    ) -> Result<Option<ModulatorHandle>, AudioError> {
        validate_slot(slot)?;
        let instance = self
            .instance(event)
            .filter(|instance| !instance.is_released())
            .ok_or_else(|| super::parameter_value::invalid("unknown or released event"))?;
        Ok(instance.modulators[slot].map(|value| value.handle(ModulatorOwner::Event(event), slot)))
    }

    pub fn modulator(&self, handle: ModulatorHandle) -> Result<Modulator, AudioError> {
        let ModulatorOwner::Event(event) = handle.owner else {
            return Err(invalid_handle());
        };
        validate_slot(handle.slot)?;
        let instance = self
            .instance(event)
            .filter(|instance| !instance.is_released())
            .ok_or_else(invalid_handle)?;
        handle.resolve(instance.modulators[handle.slot])
    }

    pub fn remove_modulator(&mut self, handle: ModulatorHandle) -> Result<(), AudioError> {
        self.modulator(handle)?;
        let ModulatorOwner::Event(event) = handle.owner else {
            return Err(invalid_handle());
        };
        self.set_modulator(event, handle.slot, None).map(|_| ())
    }

    /// Configure a slot on current and future voices of this instance. Settings
    /// survive stop/start; each new voice begins at the configured phase.
    pub fn set_modulator(
        &mut self,
        event: AudioEventId,
        slot: usize,
        modulator: Option<Modulator>,
    ) -> Result<Option<ModulatorHandle>, AudioError> {
        validate_slot(slot)?;
        if let Some(modulator) = modulator {
            modulator.validate()?;
        }
        let value = modulator.map(ModulatorSlot::new);
        self.voice_instance_mut(event)?.modulators[slot] = value;
        Ok(value.map(|value| value.handle(ModulatorOwner::Event(event), slot)))
    }
}
