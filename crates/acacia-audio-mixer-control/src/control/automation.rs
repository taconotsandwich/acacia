use super::AudioMixer;
use acacia_audio_clock::clock::automation::AutomationCurveInternal;
use acacia_audio_clock::clock::automation::AutomationTrack;
use acacia_audio_clock::clock::automation::control::AudioAutomationInternal;
use acacia_audio_clock::clock::automation::control::AudioAutomationValidationInternal;
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_clock::{AudioAutomation, AudioAutomationPoint, AudioAutomationTarget, AutomationCurve};
use acacia_audio_core::{AudioError, AudioMemory};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::mixer::topology::GraphRoutingInternal;
use std::ops::RangeInclusive;

/// Internal target host interface shared by bus mixer and voice state automation APIs.
#[doc(hidden)]
pub trait AutomationHost {
    fn automation_memory(&self) -> AudioMemory;
    fn automation_track(&self, target: AudioAutomationTarget) -> Result<&AutomationTrack, AudioError>;
    fn install_automation(
        &mut self,
        handle: AudioAutomation,
        curve: AutomationCurve,
        cancel: bool,
    ) -> Result<(), AudioError>;
}

fn automation_curve<T: AutomationHost + ?Sized>(
    host: &T,
    handle: AudioAutomation,
) -> Result<&AutomationCurve, AudioError> {
    host.automation_track(handle.target())?.get(handle)
}

#[doc(hidden)]
pub fn schedule<T: AutomationHost + ?Sized>(
    host: &mut T,
    target: AudioAutomationTarget,
    points: &[AudioAutomationPoint],
) -> Result<AudioAutomation, AudioError> {
    host.automation_track(target)?;
    let handle = AudioAutomation::new(target);
    let curve = AutomationCurve::new(points, &host.automation_memory())?;
    host.install_automation(handle, curve, false)?;
    Ok(handle)
}

#[doc(hidden)]
pub fn points<T: AutomationHost + ?Sized>(
    host: &T,
    handle: AudioAutomation,
) -> Result<&[AudioAutomationPoint], AudioError> {
    Ok(automation_curve(host, handle)?.points())
}

#[doc(hidden)]
pub fn replace<T: AutomationHost + ?Sized>(
    host: &mut T,
    handle: AudioAutomation,
    points: &[AudioAutomationPoint],
) -> Result<(), AudioError> {
    automation_curve(host, handle)?;
    let curve = AutomationCurve::new(points, &host.automation_memory())?;
    host.install_automation(handle, curve, false)
}

#[doc(hidden)]
pub fn add_point<T: AutomationHost + ?Sized>(
    host: &mut T,
    handle: AudioAutomation,
    point: AudioAutomationPoint,
) -> Result<(), AudioError> {
    let curve = automation_curve(host, handle)?.with_point(point, &host.automation_memory())?;
    host.install_automation(handle, curve, false)
}

#[doc(hidden)]
pub fn remove_points<T: AutomationHost + ?Sized>(
    host: &mut T,
    handle: AudioAutomation,
    range: RangeInclusive<u64>,
) -> Result<(), AudioError> {
    let curve = automation_curve(host, handle)?.without_points(range, &host.automation_memory())?;
    host.install_automation(handle, curve, false)
}

#[doc(hidden)]
pub fn cancel<T: AutomationHost + ?Sized>(host: &mut T, handle: AudioAutomation) -> Result<(), AudioError> {
    automation_curve(host, handle)?;
    host.install_automation(handle, AutomationCurve::default(), true)
}

impl<H: ControlHost> AudioMixer<H> {
    /// Schedule a curve, replacing and invalidating any prior handle for this target.
    pub fn schedule_automation(
        &mut self,
        target: AudioAutomationTarget,
        points: &[AudioAutomationPoint],
    ) -> Result<AudioAutomation, AudioError> {
        schedule(self, target, points)
    }

    pub fn automation_points(&self, handle: AudioAutomation) -> Result<&[AudioAutomationPoint], AudioError> {
        points(self, handle)
    }

    pub fn replace_automation(
        &mut self,
        handle: AudioAutomation,
        points: &[AudioAutomationPoint],
    ) -> Result<(), AudioError> {
        replace(self, handle, points)
    }

    pub fn add_automation_point(
        &mut self,
        handle: AudioAutomation,
        point: AudioAutomationPoint,
    ) -> Result<(), AudioError> {
        add_point(self, handle, point)
    }

    pub fn remove_automation_points(
        &mut self,
        handle: AudioAutomation,
        range: RangeInclusive<u64>,
    ) -> Result<(), AudioError> {
        remove_points(self, handle, range)
    }

    pub fn cancel_automation(&mut self, handle: AudioAutomation) -> Result<(), AudioError> {
        cancel(self, handle)
    }
}

impl<H: ControlHost> AutomationHost for AudioMixer<H> {
    fn automation_memory(&self) -> AudioMemory {
        self.memory.clone()
    }

    fn automation_track(&self, target: AudioAutomationTarget) -> Result<&AutomationTrack, AudioError> {
        match target {
            AudioAutomationTarget::EffectParameter { effect, index } => {
                self.validate_effect_handle(effect)?;
                let control = self.effect(effect).expect("validated effect");
                control.automation_bounds(index)?;
                Ok(&control.automation[index])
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
        if let AudioAutomationTarget::EffectParameter { effect, index } = handle.target() {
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
            AudioAutomationTarget::EffectParameter { effect, index } => {
                let (bus, slot) = self.validate_effect_handle(effect).expect("validated effect");
                let bus = self.bus_index(bus).expect("validated bus");
                self.buses[bus].effects[slot]
                    .as_mut()
                    .expect("validated effect")
                    .automation[index] = track;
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
