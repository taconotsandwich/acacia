use super::*;
use acacia_audio_voice::voice::modulation::ModulatorInternal;
use acacia_audio_voice::voice::modulation::control::ModulatorActionInternal;
use acacia_audio_voice::voice::modulation::control::ModulatorHandleInternal;
use acacia_audio_voice::voice::modulation::control::{
    ModulatorSlot, invalid_handle, validate_slot,
};
use acacia_audio_voice::{
    voice::modulation::Modulator, voice::modulation::ModulatorAction,
    voice::modulation::ModulatorHandle, voice::modulation::ModulatorOwner,
};

impl AudioMixer {
    /// Sidechain signals use one fixed render block of delay, in DSP samples.
    pub fn modulation_latency_frames(&self) -> usize {
        self.resources.limits.max_frames
    }

    pub fn modulator_handle(
        &self,
        bus: BusId,
        slot: usize,
    ) -> Result<Option<ModulatorHandle>, AudioError> {
        validate_slot(slot)?;
        let index = self.bus_index(bus)?;
        Ok(self.buses[index].modulators[slot]
            .map(|value| value.handle(ModulatorOwner::Bus(bus), slot)))
    }

    pub fn modulator(&self, handle: ModulatorHandle) -> Result<Modulator, AudioError> {
        let ModulatorOwner::Bus(bus) = handle.owner() else {
            return Err(invalid_handle());
        };
        validate_slot(handle.slot())?;
        let index = self.bus_index(bus)?;
        handle.resolve(self.buses[index].modulators[handle.slot()])
    }

    /// Install or clear a sample-rate bus modulator. Supports gain, insert
    /// parameters and sends. Pause (including a paused ancestor) freezes phase;
    /// mute, solo and a missing send do not. Replacement restarts phase.
    pub fn set_modulator(
        &mut self,
        bus: BusId,
        slot: usize,
        modulator: Option<Modulator>,
    ) -> Result<Option<ModulatorHandle>, AudioError> {
        validate_slot(slot)?;
        let index = self.bus_index(bus)?;
        if let Some(modulator) = modulator {
            modulator.validate_bus()?;
            modulator.validate_custom_target(|slot| {
                self.buses[index].effects[slot]
                    .as_ref()
                    .filter(|effect| {
                        effect.kind == acacia_audio_effects::dsp::DspEffectKind::Custom
                    })
                    .map(|effect| &effect.parameters[..])
            })?;
            if let acacia_audio_voice::voice::modulation::ModulationTarget::SendLevel {
                bus: target,
                ..
            } = modulator.target
            {
                self.bus_index(target)?;
                if target == bus {
                    return Err(invalid(
                        "bus modulator",
                        "send destination must differ from its source",
                    ));
                }
            }
        }
        self.sender.send(AudioCommand::SetBusModulator {
            bus,
            slot,
            modulator,
        })?;
        self.buses[index].modulators[slot] = modulator.map(ModulatorSlot::new);
        Ok(self.buses[index].modulators[slot]
            .map(|value| value.handle(ModulatorOwner::Bus(bus), slot)))
    }

    pub fn remove_modulator(&mut self, handle: ModulatorHandle) -> Result<(), AudioError> {
        self.modulator(handle)?;
        let ModulatorOwner::Bus(bus) = handle.owner() else {
            return Err(invalid_handle());
        };
        self.set_modulator(bus, handle.slot(), None).map(|_| ())
    }

    /// Reset phase, seed and sidechain history, preserving the installation.
    pub fn restart_modulator(&mut self, handle: ModulatorHandle) -> Result<(), AudioError> {
        self.control_modulator(handle, ModulatorAction::Restart { release: false })
    }

    /// Release AHDSR from its current level. Other sources reject release.
    pub fn release_modulator(&mut self, handle: ModulatorHandle) -> Result<(), AudioError> {
        self.control_modulator(handle, ModulatorAction::Release)
    }

    fn control_modulator(
        &mut self,
        handle: ModulatorHandle,
        action: ModulatorAction,
    ) -> Result<(), AudioError> {
        action.validate(self.modulator(handle)?)?;
        let ModulatorOwner::Bus(bus) = handle.owner() else {
            return Err(invalid_handle());
        };
        self.sender.send(AudioCommand::ControlBusModulator {
            bus,
            slot: handle.slot(),
            action,
        })
    }
}

#[cfg(test)]
#[path = "../../tests/mixer/modulation.rs"]
pub(crate) mod tests;
