use super::AudioState;
use acacia_audio_core::{AudioError, AudioVoiceId};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_voice::voice::modulation::control::ModulatorActionInternal;
use acacia_audio_voice::voice::modulation::control::ModulatorHandleInternal;
use acacia_audio_voice::voice::modulation::control::{invalid_handle, validate_slot};
use acacia_audio_voice::{
    voice::modulation::AudioModulation, voice::modulation::Modulator, voice::modulation::ModulatorAction,
    voice::modulation::ModulatorOwner,
};

impl AudioState {
    fn modulator_voice(&self, voice: AudioVoiceId) -> Result<&super::TrackedVoice, AudioError> {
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
    pub fn modulator_handle(&self, voice: AudioVoiceId, slot: usize) -> Result<Option<AudioModulation>, AudioError> {
        validate_slot(slot)?;
        Ok(self.modulator_voice(voice)?.modulators[slot].map(|value| value.handle(ModulatorOwner::Voice(voice), slot)))
    }

    /// Read the accepted definition, rejecting replaced or retired handles.
    pub fn modulator(&self, handle: AudioModulation) -> Result<Modulator, AudioError> {
        let ModulatorOwner::Voice(voice) = handle.owner else {
            return Err(invalid_handle());
        };
        validate_slot(handle.slot)?;
        handle.resolve(self.modulator_voice(voice)?.modulators[handle.slot])
    }

    /// Reset phase, random seed and sidechain history; retrigger AHDSR even after
    /// key-off. Preserves the handle, source position, loop state and pause state.
    pub fn restart_modulator(&mut self, handle: AudioModulation) -> Result<(), AudioError> {
        self.control_modulator(handle, ModulatorAction::Restart { release: false })
    }

    /// Begin AHDSR release from its current level. Other source kinds reject
    /// release; repeated release is idempotent until the envelope is restarted.
    pub fn release_modulator(&mut self, handle: AudioModulation) -> Result<(), AudioError> {
        self.control_modulator(handle, ModulatorAction::Release)
    }
}

impl AudioState {
    pub(crate) fn control_modulator(
        &mut self,
        handle: AudioModulation,
        action: ModulatorAction,
    ) -> Result<(), AudioError> {
        action.validate(self.modulator(handle)?)?;
        let ModulatorOwner::Voice(voice_id) = handle.owner else {
            return Err(invalid_handle());
        };
        self.send_control(AudioCommand::ControlVoiceModulator {
            voice_id,
            slot: handle.slot,
            action,
        })
    }
}
