use super::AudioState;
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_mixer::command::AudioCommand;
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

impl AudioState {
    fn modulator_voice(&self, voice: VoiceId) -> Result<&super::TrackedVoice, AudioError> {
        let tracked = self.tracked(voice)?;
        if tracked.monitor.read().state.is_terminal() {
            return Err(invalid_handle());
        }
        Ok(tracked)
    }

    /// Fixed key-signal delay used by sidechain modulators, in DSP samples.
    pub fn modulation_latency_frames(&self) -> usize {
        self.effect_format().0.max_frames
    }

    /// Find the accepted installation in a slot, or None when it is empty.
    pub fn modulator_handle(
        &self,
        voice: VoiceId,
        slot: usize,
    ) -> Result<Option<ModulatorHandle>, AudioError> {
        validate_slot(slot)?;
        Ok(self.modulator_voice(voice)?.modulators[slot]
            .map(|value| value.handle(ModulatorOwner::Voice(voice), slot)))
    }

    /// Read the accepted definition, rejecting replaced or retired handles.
    pub fn modulator(&self, handle: ModulatorHandle) -> Result<Modulator, AudioError> {
        let ModulatorOwner::Voice(voice) = handle.owner() else {
            return Err(invalid_handle());
        };
        validate_slot(handle.slot())?;
        handle.resolve(self.modulator_voice(voice)?.modulators[handle.slot()])
    }

    pub fn remove_modulator(&mut self, handle: ModulatorHandle) -> Result<(), AudioError> {
        self.modulator(handle)?;
        let ModulatorOwner::Voice(voice) = handle.owner() else {
            return Err(invalid_handle());
        };
        self.set_modulator(voice, handle.slot(), None).map(|_| ())
    }

    /// Reset phase, random seed and sidechain history; retrigger AHDSR even after
    /// key-off. Preserves the handle, source position, loop state and pause state.
    pub fn restart_modulator(&mut self, handle: ModulatorHandle) -> Result<(), AudioError> {
        self.control_modulator(handle, ModulatorAction::Restart { release: false })
    }

    /// Begin AHDSR release from its current level. Other source kinds reject
    /// release; repeated release is idempotent until the envelope is restarted.
    pub fn release_modulator(&mut self, handle: ModulatorHandle) -> Result<(), AudioError> {
        self.control_modulator(handle, ModulatorAction::Release)
    }

    /// Install or clear a sample-rate modulator. Installation restarts its
    /// phase; voice or bus pause freezes it, while seek and looping do not.
    /// Schedule the voice in the future to install slots before its first sample.
    pub fn set_modulator(
        &mut self,
        voice: VoiceId,
        slot: usize,
        modulator: Option<Modulator>,
    ) -> Result<Option<ModulatorHandle>, AudioError> {
        self.install_modulator(voice, slot, modulator, None)
    }
}

pub trait AudioStateInternal: Sized {
    fn control_modulator(
        &mut self,
        handle: ModulatorHandle,
        action: ModulatorAction,
    ) -> Result<(), AudioError>;

    fn install_modulator(
        &mut self,
        voice: VoiceId,
        slot: usize,
        modulator: Option<Modulator>,
        initial_control: Option<ModulatorAction>,
    ) -> Result<Option<ModulatorHandle>, AudioError>;
}

impl AudioStateInternal for AudioState {
    fn control_modulator(
        &mut self,
        handle: ModulatorHandle,
        action: ModulatorAction,
    ) -> Result<(), AudioError> {
        action.validate(self.modulator(handle)?)?;
        let ModulatorOwner::Voice(voice_id) = handle.owner() else {
            return Err(invalid_handle());
        };
        self.send_control(AudioCommand::ControlVoiceModulator {
            voice_id,
            slot: handle.slot(),
            action,
        })
    }

    fn install_modulator(
        &mut self,
        voice: VoiceId,
        slot: usize,
        modulator: Option<Modulator>,
        initial_control: Option<ModulatorAction>,
    ) -> Result<Option<ModulatorHandle>, AudioError> {
        validate_slot(slot)?;
        self.modulator_voice(voice)?;
        if let Some(modulator) = modulator {
            modulator.validate()?;
            modulator.validate_custom_target(|slot| {
                self.tracked_voices[&voice].effects[slot]
                    .as_ref()
                    .filter(|effect| {
                        effect.kind == acacia_audio_effects::dsp::DspEffectKind::Custom
                    })
                    .map(|effect| &effect.parameters[..])
            })?;
            if let Some(action) = initial_control {
                action.validate(modulator)?;
            }
        }
        let prepared = if modulator.is_some_and(|m| m.transposes()) {
            self.prepare_transposition(voice)?
        } else {
            None
        };
        let prepared_now = prepared.is_some();
        self.send_control(AudioCommand::SetVoiceModulator {
            voice_id: voice,
            slot,
            modulator,
            initial_control,
            prepared,
        })?;
        let tracked = self
            .tracked_voices
            .get_mut(&voice)
            .expect("validated voice");
        tracked.modulators[slot] = modulator.map(ModulatorSlot::new);
        tracked.time_stretch_prepared |= prepared_now;
        Ok(tracked.modulators[slot].map(|value| value.handle(ModulatorOwner::Voice(voice), slot)))
    }
}
