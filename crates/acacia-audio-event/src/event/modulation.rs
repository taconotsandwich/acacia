use super::AudioEvents;
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioEventId;
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_voice::voice::modulation::control::ModulatorActionInternal;
use acacia_audio_voice::voice::modulation::control::ModulatorHandleInternal;
use acacia_audio_voice::voice::modulation::control::{ModulatorSlot, invalid_handle, validate_slot};
use acacia_audio_voice::{
    voice::modulation::AudioModulation, voice::modulation::Modulator, voice::modulation::ModulatorAction,
    voice::modulation::ModulatorOwner,
};

impl AudioEvents {
    /// Find an event's authored modulator in `slot`.
    pub fn modulator_handle(&self, event: AudioEventId, slot: usize) -> Result<Option<AudioModulation>, AudioError> {
        validate_slot(slot)?;
        let instance = self
            .instance(event)
            .filter(|instance| !instance.is_released())
            .ok_or_else(|| acacia_audio_event_model::parameter_value::invalid("unknown or released event"))?;
        Ok(instance.modulators[slot].map(|value| value.handle(ModulatorOwner::Event(event), slot)))
    }

    pub fn modulator(&self, handle: AudioModulation) -> Result<Modulator, AudioError> {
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

    /// Restart this slot on current voices, preserving source transport and the
    /// handle. Future voices start their configured definition normally. Event
    /// updates retry delivery under queue pressure and preserve control order.
    pub fn restart_modulator(&mut self, handle: AudioModulation) -> Result<(), AudioError> {
        self.control_modulator(handle, ModulatorAction::Restart { release: false })
    }

    /// Release this AHDSR slot on current voices. Unlike event key-off, this
    /// leaves source loops and future voices alone. Other source kinds reject it.
    pub fn release_modulator(&mut self, handle: AudioModulation) -> Result<(), AudioError> {
        self.control_modulator(handle, ModulatorAction::Release)
    }

    fn control_modulator(&mut self, handle: AudioModulation, action: ModulatorAction) -> Result<(), AudioError> {
        action.validate(self.modulator(handle)?)?;
        let ModulatorOwner::Event(event) = handle.owner else {
            return Err(invalid_handle());
        };
        self.voice_instance_mut(event)?.modulators[handle.slot]
            .as_mut()
            .expect("validated modulator")
            .request(action);
        Ok(())
    }
}

impl super::EventInstance {
    pub(super) fn key_off_modulators(&mut self) {
        self.key_off = true;
        for value in self.modulators.iter_mut().flatten() {
            if matches!(
                value.definition.source,
                acacia_audio_voice::voice::modulation::ModulatorSource::Ahdsr { .. }
            ) {
                value.request(ModulatorAction::Release);
            }
        }
    }
}

pub(super) fn sync_modulators(
    voice: &mut super::instance::EventVoice,
    desired: &[Option<ModulatorSlot>; acacia_audio_voice::voice::modulation::MAX_MODULATORS],
    audio: &mut acacia_audio_device::AudioState,
) -> Result<(), AudioError> {
    for (slot, &desired) in desired.iter().enumerate() {
        let previous = voice.modulators[slot];
        if let Some(action) = desired.and_then(|value| value.control_since(previous)) {
            let handle = audio.modulator_handle(voice.id, slot)?.ok_or_else(invalid_handle)?;
            audio.control_modulator(handle, action)?;
        }
        voice.modulators[slot] = desired;
    }
    Ok(())
}
