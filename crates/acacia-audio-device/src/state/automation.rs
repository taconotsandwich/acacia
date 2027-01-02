use super::AudioState;
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_clock::clock::automation::control::{
    AudioAutomationTargetInternal, AudioAutomationValidationInternal,
};
use acacia_audio_clock::clock::automation::{AutomationCurveInternal as _, AutomationTrack};
use acacia_audio_clock::{AudioAutomation, AudioAutomationPoint, AudioAutomationTarget, AutomationCurve};
use acacia_audio_core::{AudioError, AudioMemory};
use acacia_audio_effects::AudioEffectParameterIdInternal as _;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer_control::control::effect_control::EffectControlInternal as _;
use acacia_audio_mixer_control::engine::{self as automation, AutomationHost};
use std::ops::RangeInclusive;

impl AudioState {
    /// Schedule a curve, replacing and invalidating any prior handle for this target.
    pub fn schedule_automation(
        &mut self,
        target: AudioAutomationTarget,
        points: &[AudioAutomationPoint],
    ) -> Result<AudioAutomation, AudioError> {
        automation::schedule(self, target, points)
    }

    pub fn automation_points(&self, handle: AudioAutomation) -> Result<&[AudioAutomationPoint], AudioError> {
        automation::points(self, handle)
    }

    pub fn replace_automation(
        &mut self,
        handle: AudioAutomation,
        points: &[AudioAutomationPoint],
    ) -> Result<(), AudioError> {
        automation::replace(self, handle, points)
    }

    pub fn add_automation_point(
        &mut self,
        handle: AudioAutomation,
        point: AudioAutomationPoint,
    ) -> Result<(), AudioError> {
        automation::add_point(self, handle, point)
    }

    pub fn remove_automation_points(
        &mut self,
        handle: AudioAutomation,
        range: RangeInclusive<u64>,
    ) -> Result<(), AudioError> {
        automation::remove_points(self, handle, range)
    }

    pub fn cancel_automation(&mut self, handle: AudioAutomation) -> Result<(), AudioError> {
        automation::cancel(self, handle)
    }
}

impl AutomationHost for AudioState {
    fn automation_memory(&self) -> AudioMemory {
        self.memory()
    }

    fn automation_track(&self, target: AudioAutomationTarget) -> Result<&AutomationTrack, AudioError> {
        if let AudioAutomationTarget::EffectParameter { effect, parameter } = target {
            let control = self.effect(effect).ok_or(AudioError::InvalidParameter {
                name: "effect",
                reason: "effect handle is stale or belongs to another target",
            })?;
            control.automation_bounds(parameter)?;
            return Ok(&control.automation()[parameter.index()]);
        }
        let tracked = self.tracked(target.voice()?)?;
        if matches!(target, AudioAutomationTarget::VoiceTransposition(_)) {
            super::time_stretch::require_format(tracked)?;
            return Ok(&tracked.transpose_automation);
        }
        Ok(&tracked.automation
            [target.voice_slot(|bus, tap| acacia_audio_voice::voice::routing::send_slot(&tracked.sends, bus, tap))?])
    }

    fn install_automation(
        &mut self,
        handle: AudioAutomation,
        curve: AutomationCurve,
        cancel: bool,
    ) -> Result<(), AudioError> {
        handle.target().validate(&curve)?;
        let voice = handle.target().voice()?;
        self.automation_track(handle.target())?;
        if let AudioAutomationTarget::EffectParameter { effect, parameter } = handle.target() {
            let (min, max) = self
                .effect(effect)
                .expect("validated effect")
                .automation_bounds(parameter)?;
            curve.validate_range(min, max)?;
        }
        let prepared =
            if matches!(handle.target(), AudioAutomationTarget::VoiceTransposition(_)) && curve.bounds().is_some() {
                self.prepare_transposition(voice)?
            } else {
                None
            };
        let prepared_now = prepared.is_some();
        self.send_control(AudioCommand::SetAutomation {
            target: handle.target(),
            curve: curve.clone(),
            prepared,
        })?;
        let track = AutomationTrack {
            handle: (!cancel).then_some(handle),
            curve,
        };
        let tracked = self.tracked_voices.get_mut(&voice).expect("validated voice");
        if matches!(handle.target(), AudioAutomationTarget::VoiceTransposition(_)) {
            tracked.transpose_automation = track;
            tracked.time_stretch_prepared |= prepared_now;
        } else if let AudioAutomationTarget::EffectParameter { effect, parameter } = handle.target() {
            tracked.effects[effect.slot()]
                .as_mut()
                .expect("validated effect")
                .automation_mut()[parameter.index()] = track;
        } else {
            let slot = handle
                .target()
                .voice_slot(|bus, tap| acacia_audio_voice::voice::routing::send_slot(&tracked.sends, bus, tap))
                .expect("validated target");
            tracked.automation[slot] = track;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/effect_automation.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "../tests/transpose_automation.rs"]
pub(crate) mod transpose_tests;
