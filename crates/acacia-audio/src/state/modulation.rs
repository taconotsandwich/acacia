use super::AudioState;
use crate::voice::modulation::control::{ModulatorSlot, invalid_handle, validate_slot};
use crate::{AudioCommand, AudioError, Modulator, ModulatorHandle, ModulatorOwner, VoiceId};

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
        let ModulatorOwner::Voice(voice) = handle.owner else {
            return Err(invalid_handle());
        };
        validate_slot(handle.slot)?;
        handle.resolve(self.modulator_voice(voice)?.modulators[handle.slot])
    }

    pub fn remove_modulator(&mut self, handle: ModulatorHandle) -> Result<(), AudioError> {
        self.modulator(handle)?;
        let ModulatorOwner::Voice(voice) = handle.owner else {
            return Err(invalid_handle());
        };
        self.set_modulator(voice, handle.slot, None).map(|_| ())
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
        validate_slot(slot)?;
        self.modulator_voice(voice)?;
        if let Some(modulator) = modulator {
            modulator.validate()?;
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

#[cfg(test)]
#[path = "../tests/modulator_handles.rs"]
mod tests;
