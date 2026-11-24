use super::AudioEvents;
use acacia_audio_core::AudioError;
use acacia_audio_device::state::modulation::AudioStateInternal as _;
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::voice::modulation::ModulatorInternal;
use acacia_audio_mixer::voice::modulation::control::ModulatorActionInternal;
use acacia_audio_mixer::voice::modulation::control::ModulatorHandleInternal;
use acacia_audio_mixer::voice::modulation::control::{
    ModulatorSlot, invalid_handle, validate_slot,
};
use acacia_audio_mixer::{
    voice::modulation::Modulator, voice::modulation::ModulatorAction,
    voice::modulation::ModulatorHandle, voice::modulation::ModulatorOwner,
};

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
            .ok_or_else(|| {
                acacia_audio_device::event::parameter_value::invalid("unknown or released event")
            })?;
        Ok(instance.modulators[slot].map(|value| value.handle(ModulatorOwner::Event(event), slot)))
    }

    pub fn modulator(&self, handle: ModulatorHandle) -> Result<Modulator, AudioError> {
        let ModulatorOwner::Event(event) = handle.owner() else {
            return Err(invalid_handle());
        };
        validate_slot(handle.slot())?;
        let instance = self
            .instance(event)
            .filter(|instance| !instance.is_released())
            .ok_or_else(invalid_handle)?;
        handle.resolve(instance.modulators[handle.slot()])
    }

    pub fn remove_modulator(&mut self, handle: ModulatorHandle) -> Result<(), AudioError> {
        self.modulator(handle)?;
        let ModulatorOwner::Event(event) = handle.owner() else {
            return Err(invalid_handle());
        };
        self.set_modulator(event, handle.slot(), None).map(|_| ())
    }

    /// Restart this slot on current voices, preserving source transport and the
    /// handle. Future voices start their configured definition normally. Event
    /// updates retry delivery under queue pressure and preserve control order.
    pub fn restart_modulator(&mut self, handle: ModulatorHandle) -> Result<(), AudioError> {
        self.control_modulator(handle, ModulatorAction::Restart { release: false })
    }

    /// Release this AHDSR slot on current voices. Unlike event key-off, this
    /// leaves source loops and future voices alone. Other source kinds reject it.
    pub fn release_modulator(&mut self, handle: ModulatorHandle) -> Result<(), AudioError> {
        self.control_modulator(handle, ModulatorAction::Release)
    }

    fn control_modulator(
        &mut self,
        handle: ModulatorHandle,
        action: ModulatorAction,
    ) -> Result<(), AudioError> {
        action.validate(self.modulator(handle)?)?;
        let ModulatorOwner::Event(event) = handle.owner() else {
            return Err(invalid_handle());
        };
        self.voice_instance_mut(event)?.modulators[handle.slot()]
            .as_mut()
            .expect("validated modulator")
            .request(action);
        Ok(())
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
            let instance = self
                .instance(event)
                .filter(|instance| !instance.is_released())
                .ok_or_else(|| {
                    acacia_audio_device::event::parameter_value::invalid(
                        "unknown or released event",
                    )
                })?;
            modulator.validate_custom_target(|slot| {
                instance
                    .effects
                    .get(slot)
                    .filter(|effect| {
                        effect.schema.kind() == acacia_audio_effects::dsp::DspEffectKind::Custom
                    })
                    .map(|effect| effect.schema.descriptors())
            })?;
        }
        let value = modulator.map(ModulatorSlot::new);
        self.voice_instance_mut(event)?.modulators[slot] = value;
        Ok(value.map(|value| value.handle(ModulatorOwner::Event(event), slot)))
    }
}

impl super::EventInstance {
    pub(super) fn key_off_modulators(&mut self) {
        self.key_off = true;
        for value in self.modulators.iter_mut().flatten() {
            if matches!(
                value.definition.source,
                acacia_audio_mixer::voice::modulation::ModulatorSource::Ahdsr { .. }
            ) {
                value.request(ModulatorAction::Release);
            }
        }
    }
}

pub(super) fn sync_modulators(
    voice: &mut super::instance::EventVoice,
    desired: &[Option<ModulatorSlot>; acacia_audio_mixer::voice::modulation::MAX_MODULATORS],
    audio: &mut acacia_audio_device::AudioState,
) -> Result<(), AudioError> {
    for (slot, &desired) in desired.iter().enumerate() {
        let previous = voice.modulators[slot];
        let same = match (desired, previous) {
            (Some(a), Some(b)) => a.same_installation(b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            audio.install_modulator(
                voice.id,
                slot,
                desired.map(|value| value.definition),
                desired.and_then(|value| value.control_since(None)),
            )?;
        } else if let Some(action) = desired.and_then(|value| value.control_since(previous)) {
            let handle = audio
                .modulator_handle(voice.id, slot)?
                .ok_or_else(invalid_handle)?;
            audio.control_modulator(handle, action)?;
        }
        voice.modulators[slot] = desired;
    }
    Ok(())
}
