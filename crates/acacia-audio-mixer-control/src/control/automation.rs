use super::AudioMixer;
use crate::engine::{self, AutomationHost};
use acacia_audio_clock::clock::automation::AutomationCurveInternal;
use acacia_audio_clock::clock::automation::AutomationTrack;
use acacia_audio_clock::clock::automation::control::AudioAutomationValidationInternal;
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_clock::{AudioAutomation, AudioAutomationPoint, AudioAutomationTarget, AutomationCurve};
use acacia_audio_core::{AudioError, AudioMemory};
use acacia_audio_effects::AudioEffectParameterIdInternal as _;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::mixer::topology::GraphRoutingInternal;
use std::ops::RangeInclusive;

impl<H: ControlHost> AudioMixer<H> {
    /// Schedule a curve, replacing and invalidating any prior handle for this target.
    pub(crate) fn schedule_automation(
        &mut self,
        target: AudioAutomationTarget,
        points: &[AudioAutomationPoint],
    ) -> Result<AudioAutomation, AudioError> {
        engine::schedule(self, target, points)
    }

    pub(crate) fn automation_points(&self, handle: AudioAutomation) -> Result<&[AudioAutomationPoint], AudioError> {
        engine::points(self, handle)
    }

    pub(crate) fn replace_automation(
        &mut self,
        handle: AudioAutomation,
        points: &[AudioAutomationPoint],
    ) -> Result<(), AudioError> {
        engine::replace(self, handle, points)
    }

    pub(crate) fn add_automation_point(
        &mut self,
        handle: AudioAutomation,
        point: AudioAutomationPoint,
    ) -> Result<(), AudioError> {
        engine::add_point(self, handle, point)
    }

    pub(crate) fn remove_automation_points(
        &mut self,
        handle: AudioAutomation,
        range: RangeInclusive<u64>,
    ) -> Result<(), AudioError> {
        engine::remove_points(self, handle, range)
    }

    pub(crate) fn cancel_automation(&mut self, handle: AudioAutomation) -> Result<(), AudioError> {
        engine::cancel(self, handle)
    }
}

impl<H: ControlHost> AutomationHost for AudioMixer<H> {
    fn automation_memory(&self) -> AudioMemory {
        self.memory.clone()
    }

    fn automation_track(&self, target: AudioAutomationTarget) -> Result<&AutomationTrack, AudioError> {
        match target {
            AudioAutomationTarget::EffectParameter { effect, parameter } => {
                self.validate_effect_handle(effect)?;
                let control = self.effect(effect).expect("validated effect");
                control.automation_bounds(parameter)?;
                Ok(&control.automation[parameter.index()])
            }
            AudioAutomationTarget::BusGain(bus) => Ok(&self
                .bus(bus)
                .ok_or(AudioError::InvalidParameter {
                    name: "bus",
                    reason: "unknown bus",
                })?
                .automation),
            AudioAutomationTarget::BusSend {
                source,
                destination,
                tap,
            } => {
                let slot = self
                    .layout
                    .send_index(source, destination, tap)
                    .ok_or(AudioError::InvalidParameter {
                        name: "send",
                        reason: "automation requires an existing send",
                    })?;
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
        handle: AudioAutomation,
        curve: AutomationCurve,
        cancel: bool,
    ) -> Result<(), AudioError> {
        handle.target().validate(&curve)?;
        self.automation_track(handle.target())?;
        if let AudioAutomationTarget::EffectParameter { effect, parameter } = handle.target() {
            let (min, max) = self
                .effect(effect)
                .expect("validated effect")
                .automation_bounds(parameter)?;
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
            AudioAutomationTarget::EffectParameter { effect, parameter } => {
                let (bus, slot) = self.validate_effect_handle(effect).expect("validated effect");
                let bus = self.bus_index(bus).expect("validated bus");
                self.buses[bus].effects[slot]
                    .as_mut()
                    .expect("validated effect")
                    .automation[parameter.index()] = track;
            }
            AudioAutomationTarget::BusGain(bus) => {
                self.buses
                    .iter_mut()
                    .find(|info| info.id == bus)
                    .expect("validated bus")
                    .automation = track
            }
            AudioAutomationTarget::BusSend {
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

#[cfg(test)]
#[path = "../tests/control/automation.rs"]
mod tests;
