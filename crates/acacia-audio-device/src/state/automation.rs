use super::AudioState;
use acacia_audio_clock::clock::automation::AutomationCurveInternal;
use acacia_audio_clock::clock::automation::AutomationTrack;
use acacia_audio_clock::clock::automation::control::AutomationHandleInternal;
use acacia_audio_clock::clock::automation::control::ClockAutomationTargetInternal;
use acacia_audio_clock::clock::automation::control::ClockAutomationValidationInternal;
use acacia_audio_clock::{
    AutomationCurve, AutomationHandle, AutomationPoint, ClockAutomationTarget,
};
use acacia_audio_core::AudioError;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer_control::control::effect_control::EffectControlInternal as _;
use std::ops::RangeInclusive;

impl AudioState {
    /// Schedule a curve, replacing and invalidating any prior handle for this target.
    pub fn schedule_automation(
        &mut self,
        target: ClockAutomationTarget,
        points: &[AutomationPoint],
    ) -> Result<AutomationHandle, AudioError> {
        self.automation_track(target)?;
        let handle = AutomationHandle::new(target);
        self.install_automation(handle, AutomationCurve::new(points, &self.memory())?, false)?;
        Ok(handle)
    }

    pub fn automation_points(
        &self,
        handle: AutomationHandle,
    ) -> Result<&[AutomationPoint], AudioError> {
        Ok(self.automation_curve(handle)?.points())
    }

    pub fn replace_automation(
        &mut self,
        handle: AutomationHandle,
        points: &[AutomationPoint],
    ) -> Result<(), AudioError> {
        self.automation_curve(handle)?;
        self.install_automation(handle, AutomationCurve::new(points, &self.memory())?, false)
    }

    pub fn add_automation_point(
        &mut self,
        handle: AutomationHandle,
        point: AutomationPoint,
    ) -> Result<(), AudioError> {
        let curve = self
            .automation_curve(handle)?
            .with_point(point, &self.memory())?;
        self.install_automation(handle, curve, false)
    }

    pub fn remove_automation_points(
        &mut self,
        handle: AutomationHandle,
        range: RangeInclusive<u64>,
    ) -> Result<(), AudioError> {
        let curve = self
            .automation_curve(handle)?
            .without_points(range, &self.memory())?;
        self.install_automation(handle, curve, false)
    }

    pub fn cancel_automation(&mut self, handle: AutomationHandle) -> Result<(), AudioError> {
        self.automation_curve(handle)?;
        self.install_automation(handle, AutomationCurve::default(), true)
    }

    fn automation_curve(&self, handle: AutomationHandle) -> Result<&AutomationCurve, AudioError> {
        self.automation_track(handle.target())?.get(handle)
    }

    fn automation_track(
        &self,
        target: ClockAutomationTarget,
    ) -> Result<&AutomationTrack, AudioError> {
        if let ClockAutomationTarget::EffectParameter { effect, index } = target {
            let control = self.effect(effect).ok_or(AudioError::InvalidParameter {
                name: "effect",
                reason: "effect handle is stale or belongs to another target",
            })?;
            control.automation_bounds(index)?;
            return Ok(&control.automation()[index]);
        }
        let tracked = self.tracked(target.voice()?)?;
        if matches!(target, ClockAutomationTarget::VoiceTransposition(_)) {
            super::time_stretch::require_format(tracked)?;
            return Ok(&tracked.transpose_automation);
        }
        Ok(&tracked.automation[target.voice_slot(|bus, tap| {
            acacia_audio_voice::voice::routing::send_slot(&tracked.sends, bus, tap)
        })?])
    }

    fn install_automation(
        &mut self,
        handle: AutomationHandle,
        curve: AutomationCurve,
        cancel: bool,
    ) -> Result<(), AudioError> {
        handle.target().validate(&curve)?;
        let voice = handle.target().voice()?;
        self.automation_track(handle.target())?;
        if let ClockAutomationTarget::EffectParameter { effect, index } = handle.target() {
            let (min, max) = self
                .effect(effect)
                .expect("validated effect")
                .automation_bounds(index)?;
            curve.validate_range(min, max)?;
        }
        let prepared = if matches!(
            handle.target(),
            ClockAutomationTarget::VoiceTransposition(_)
        ) && curve.bounds().is_some()
        {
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
        let tracked = self
            .tracked_voices
            .get_mut(&voice)
            .expect("validated voice");
        if matches!(
            handle.target(),
            ClockAutomationTarget::VoiceTransposition(_)
        ) {
            tracked.transpose_automation = track;
            tracked.time_stretch_prepared |= prepared_now;
        } else if let ClockAutomationTarget::EffectParameter { effect, index } = handle.target() {
            tracked.effects[effect.slot]
                .as_mut()
                .expect("validated effect")
                .automation_mut()[index] = track;
        } else {
            let slot = handle
                .target()
                .voice_slot(|bus, tap| {
                    acacia_audio_voice::voice::routing::send_slot(&tracked.sends, bus, tap)
                })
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
