//! The automation calls the bus mixer and the voices share. Games cannot name
//! this module.

use std::ops::RangeInclusive;

use acacia_audio_clock::clock::automation::AutomationTrack;
use acacia_audio_clock::clock::automation::control::AudioAutomationInternal;
use acacia_audio_clock::{AudioAutomation, AudioAutomationPoint, AudioAutomationTarget, AutomationCurve};
use acacia_audio_core::{AudioError, AudioMemory};

/// What holds the automation curves of its targets: the bus mixer and the voices.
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

pub fn points<T: AutomationHost + ?Sized>(
    host: &T,
    handle: AudioAutomation,
) -> Result<&[AudioAutomationPoint], AudioError> {
    Ok(automation_curve(host, handle)?.points())
}

pub fn replace<T: AutomationHost + ?Sized>(
    host: &mut T,
    handle: AudioAutomation,
    points: &[AudioAutomationPoint],
) -> Result<(), AudioError> {
    automation_curve(host, handle)?;
    let curve = AutomationCurve::new(points, &host.automation_memory())?;
    host.install_automation(handle, curve, false)
}

pub fn add_point<T: AutomationHost + ?Sized>(
    host: &mut T,
    handle: AudioAutomation,
    point: AudioAutomationPoint,
) -> Result<(), AudioError> {
    let curve = automation_curve(host, handle)?.with_point(point, &host.automation_memory())?;
    host.install_automation(handle, curve, false)
}

pub fn remove_points<T: AutomationHost + ?Sized>(
    host: &mut T,
    handle: AudioAutomation,
    range: RangeInclusive<u64>,
) -> Result<(), AudioError> {
    let curve = automation_curve(host, handle)?.without_points(range, &host.automation_memory())?;
    host.install_automation(handle, curve, false)
}

pub fn cancel<T: AutomationHost + ?Sized>(host: &mut T, handle: AudioAutomation) -> Result<(), AudioError> {
    automation_curve(host, handle)?;
    host.install_automation(handle, AutomationCurve::default(), true)
}
