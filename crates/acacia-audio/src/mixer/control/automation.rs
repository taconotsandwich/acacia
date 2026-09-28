use super::AudioMixer;
use crate::clock::automation::AutomationTrack;
use crate::{
    AudioCommand, AudioError, AutomationCurve, AutomationHandle, AutomationPoint,
    ClockAutomationTarget,
};
use std::ops::RangeInclusive;

impl AudioMixer {
    /// Schedule a curve, replacing and invalidating any prior handle for this target.
    pub fn schedule_automation(
        &mut self,
        target: ClockAutomationTarget,
        points: &[AutomationPoint],
    ) -> Result<AutomationHandle, AudioError> {
        self.automation_track(target)?;
        let handle = AutomationHandle::new(target);
        self.install_automation(handle, AutomationCurve::new(points)?, false)?;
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
        self.install_automation(handle, AutomationCurve::new(points)?, false)
    }

    pub fn add_automation_point(
        &mut self,
        handle: AutomationHandle,
        point: AutomationPoint,
    ) -> Result<(), AudioError> {
        let curve = self.automation_curve(handle)?.with_point(point)?;
        self.install_automation(handle, curve, false)
    }

    pub fn remove_automation_points(
        &mut self,
        handle: AutomationHandle,
        range: RangeInclusive<u64>,
    ) -> Result<(), AudioError> {
        let curve = self.automation_curve(handle)?.without_points(range)?;
        self.install_automation(handle, curve, false)
    }

    pub fn cancel_automation(&mut self, handle: AutomationHandle) -> Result<(), AudioError> {
        self.automation_curve(handle)?;
        self.install_automation(handle, AutomationCurve::default(), true)
    }

    fn automation_curve(&self, handle: AutomationHandle) -> Result<&AutomationCurve, AudioError> {
        self.automation_track(handle.target)?.get(handle)
    }

    fn automation_track(
        &self,
        target: ClockAutomationTarget,
    ) -> Result<&AutomationTrack, AudioError> {
        let bus = target.bus()?;
        Ok(&self
            .bus(bus)
            .ok_or(AudioError::InvalidParameter {
                name: "bus",
                reason: "unknown bus",
            })?
            .automation)
    }

    fn install_automation(
        &mut self,
        handle: AutomationHandle,
        curve: AutomationCurve,
        cancel: bool,
    ) -> Result<(), AudioError> {
        handle.target.validate(&curve)?;
        self.sender.send(AudioCommand::SetAutomation {
            target: handle.target,
            curve: curve.clone(),
        })?;
        let track = AutomationTrack {
            handle: (!cancel).then_some(handle),
            curve,
        };
        let bus = handle.target.bus()?;
        self.buses
            .iter_mut()
            .find(|info| info.id == bus)
            .expect("validated bus")
            .automation = track;
        Ok(())
    }
}
