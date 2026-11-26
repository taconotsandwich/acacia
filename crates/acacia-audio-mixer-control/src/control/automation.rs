use super::AudioMixer;
use acacia_audio_clock::clock::automation::AutomationCurveInternal;
use acacia_audio_clock::clock::automation::AutomationTrack;
use acacia_audio_clock::clock::automation::control::AutomationHandleInternal;
use acacia_audio_clock::clock::automation::control::ClockAutomationValidationInternal;
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_clock::{
    AutomationCurve, AutomationHandle, AutomationPoint, ClockAutomationTarget,
};
use acacia_audio_core::AudioError;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::mixer::topology::GraphRoutingInternal;
use std::ops::RangeInclusive;

impl<H: ControlHost> AudioMixer<H> {
    /// Schedule a curve, replacing and invalidating any prior handle for this target.
    pub fn schedule_automation(
        &mut self,
        target: ClockAutomationTarget,
        points: &[AutomationPoint],
    ) -> Result<AutomationHandle, AudioError> {
        self.automation_track(target)?;
        let handle = AutomationHandle::new(target);
        self.install_automation(handle, AutomationCurve::new(points, &self.memory)?, false)?;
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
        self.install_automation(handle, AutomationCurve::new(points, &self.memory)?, false)
    }

    pub fn add_automation_point(
        &mut self,
        handle: AutomationHandle,
        point: AutomationPoint,
    ) -> Result<(), AudioError> {
        let curve = self
            .automation_curve(handle)?
            .with_point(point, &self.memory)?;
        self.install_automation(handle, curve, false)
    }

    pub fn remove_automation_points(
        &mut self,
        handle: AutomationHandle,
        range: RangeInclusive<u64>,
    ) -> Result<(), AudioError> {
        let curve = self
            .automation_curve(handle)?
            .without_points(range, &self.memory)?;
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
        match target {
            ClockAutomationTarget::EffectParameter { effect, index } => {
                self.validate_effect_handle(effect)?;
                let control = self.effect(effect).expect("validated effect");
                control.automation_bounds(index)?;
                Ok(&control.automation[index])
            }
            ClockAutomationTarget::BusGain(bus) => Ok(&self
                .bus(bus)
                .ok_or(AudioError::InvalidParameter {
                    name: "bus",
                    reason: "unknown bus",
                })?
                .automation),
            ClockAutomationTarget::BusSend {
                source,
                destination,
                tap,
            } => {
                let slot = self.layout.send_index(source, destination, tap).ok_or(
                    AudioError::InvalidParameter {
                        name: "send",
                        reason: "automation requires an existing send",
                    },
                )?;
                Ok(&self.send_automation[slot])
            }
            _ => Err(AudioError::InvalidParameter {
                name: "automation",
                reason: "use AudioState for voice automation",
            }),
        }
    }

    fn install_automation(
        &mut self,
        handle: AutomationHandle,
        curve: AutomationCurve,
        cancel: bool,
    ) -> Result<(), AudioError> {
        handle.target().validate(&curve)?;
        self.automation_track(handle.target())?;
        if let ClockAutomationTarget::EffectParameter { effect, index } = handle.target() {
            let (min, max) = self
                .effect(effect)
                .expect("validated effect")
                .automation_bounds(index)?;
            curve.validate_range(min, max)?;
        }
        self.sender.send(AudioCommand::SetAutomation {
            target: handle.target(),
            curve: curve.clone(),
            prepared: None,
        })?;
        let track = AutomationTrack {
            handle: (!cancel).then_some(handle),
            curve,
        };
        match handle.target() {
            ClockAutomationTarget::EffectParameter { effect, index } => {
                let (bus, slot) = self
                    .validate_effect_handle(effect)
                    .expect("validated effect");
                let bus = self.bus_index(bus).expect("validated bus");
                self.buses[bus].effects[slot]
                    .as_mut()
                    .expect("validated effect")
                    .automation[index] = track;
            }
            ClockAutomationTarget::BusGain(bus) => {
                self.buses
                    .iter_mut()
                    .find(|info| info.id == bus)
                    .expect("validated bus")
                    .automation = track
            }
            ClockAutomationTarget::BusSend {
                source,
                destination,
                tap,
            } => {
                let slot = self
                    .layout
                    .send_index(source, destination, tap)
                    .expect("validated send");
                self.send_automation[slot] = track;
            }
            _ => unreachable!("validated bus automation"),
        }
        Ok(())
    }
}
