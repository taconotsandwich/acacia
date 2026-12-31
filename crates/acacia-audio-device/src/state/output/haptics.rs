//! Motion: a bus's envelope driving a device's rumble. The audio thread's
//! analyzer publishes the level through atomics, and only the main thread ever
//! calls the motors. The bus tap is post-fader, so what the mix does to the bus
//! it also does to the motion.

use crate::{AudioMixer, AudioState};
use acacia_audio_analysis::AudioEnvelopeOptions;
use acacia_audio_core::{AudioBusId, AudioError};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
/// How long one update keeps a device moving. It outlives a normal frame, so
/// motion is continuous, and a stalled mix (pause, a lost output) stops by itself.
pub const LEASE_SECONDS: f32 = 0.1;

/// The motors of the devices a bus moves, by input device id. Audio owns no
/// devices: the host that runs both audio and input hands over the devices'
/// providers through this.
pub trait HapticMotors {
    /// Run both motors of `device` at `low` and `high`, each 0..=1, for
    /// `lease_seconds` unless renewed.
    fn set_haptics(&mut self, device: u32, low: f32, high: f32, lease_seconds: f32);
    fn stop_haptics(&mut self, device: u32);
}

struct HapticBus {
    name: String,
    bus: AudioBusId,
    device: u32,
    low_gain: f32,
    high_gain: f32,
    envelope: AudioEnvelopeOptions,
    started_envelope: bool,
    sequence: Option<u64>,
    level: f32,
    moving: bool,
}

#[derive(Default)]
pub(crate) struct HapticBuses {
    rows: Vec<HapticBus>,
    /// Devices of removed rows, to stop on the next drive.
    stopping: Vec<u32>,
}
fn invalid(name: &'static str, reason: &'static str) -> AudioError {
    AudioError::InvalidParameter { name, reason }
}

fn validate_gain(name: &'static str, gain: f32) -> Result<(), AudioError> {
    if gain.is_finite() && gain >= 0.0 {
        Ok(())
    } else {
        Err(invalid(name, "must be finite and at least zero"))
    }
}

impl AudioState {
    /// Move `device` with the envelope of `bus`: each motor runs at the level
    /// times its gain, clamped to 0..=1. A bus and a device each take one row.
    /// A meter already measuring this bus shares its analyzer, whose attack and
    /// release then win over `envelope`. Nothing moves until [`Self::drive_haptics`].
    pub fn start_haptic_bus(
        &mut self,
        mixer: &mut AudioMixer,
        bus: &str,
        device: u32,
        low_gain: f32,
        high_gain: f32,
        envelope: &AudioEnvelopeOptions,
    ) -> Result<(), AudioError> {
        validate_gain("low_gain", low_gain)?;
        validate_gain("high_gain", high_gain)?;
        let id = mixer
            .find_bus(bus)
            .ok_or_else(|| AudioError::InvalidBus(bus.to_owned()))?;
        let rows = &self.lanes.output.haptics.rows;
        if rows.iter().any(|row| row.name == bus) {
            return Err(invalid("bus", "already drives a device"));
        }
        if rows.iter().any(|row| row.device == device) {
            return Err(invalid("device", "already driven by a bus"));
        }
        let started_envelope = !mixer.envelope_running(id);
        if started_envelope {
            mixer.start_envelope(id, envelope)?;
        }
        self.lanes.output.haptics.rows.push(HapticBus {
            name: bus.to_owned(),
            bus: id,
            device,
            low_gain,
            high_gain,
            envelope: *envelope,
            started_envelope,
            sequence: None,
            level: 0.0,
            moving: false,
        });
        Ok(())
    }

    /// Stop driving from `bus`. The next drive stops the device. Returns whether
    /// a row was removed; a command queue that refuses the stop changes nothing.
    pub fn stop_haptic_bus(&mut self, mixer: &mut AudioMixer, bus: &str) -> Result<bool, AudioError> {
        let haptics = &mut self.lanes.output.haptics;
        let Some(index) = haptics.rows.iter().position(|row| row.name == bus) else {
            return Ok(false);
        };
        if haptics.rows[index].started_envelope {
            mixer.stop_envelope(haptics.rows[index].bus)?;
        }
        let row = haptics.rows.remove(index);
        haptics.stopping.push(row.device);
        Ok(true)
    }

    pub fn haptic_buses(&self) -> impl Iterator<Item = &str> {
        self.lanes.output.haptics.rows.iter().map(|row| row.name.as_str())
    }

    /// The device a bus drives, and the level and gains it last used.
    pub fn haptic_bus(&self, bus: &str) -> Option<(u32, f32, f32, f32)> {
        let rows = &self.lanes.output.haptics.rows;
        let row = rows.iter().find(|row| row.name == bus)?;
        Some((row.device, row.level, row.low_gain, row.high_gain))
    }

    /// The envelope settings a row was started with, so the row can be started
    /// again as it was. A meter that was already measuring the bus keeps its own.
    pub fn haptic_bus_envelope(&self, bus: &str) -> Option<AudioEnvelopeOptions> {
        let rows = &self.lanes.output.haptics.rows;
        Some(rows.iter().find(|row| row.name == bus)?.envelope)
    }

    /// Pass each bus's newest envelope to `motors`. Call it once a frame on
    /// the main thread. Only a new analyzer block renews a device's lease, a
    /// device goes quiet with one stop, and removed rows stop here.
    pub fn drive_haptics(&mut self, mixer: &AudioMixer, motors: &mut dyn HapticMotors) {
        let haptics = &mut self.lanes.output.haptics;
        for device in haptics.stopping.drain(..) {
            motors.stop_haptics(device);
        }
        for row in &mut haptics.rows {
            let Some(snapshot) = mixer.envelope(row.bus) else {
                continue;
            };
            if row.sequence == Some(snapshot.sequence) {
                continue;
            }
            row.sequence = Some(snapshot.sequence);
            row.level = snapshot.level;
            let low = (snapshot.level * row.low_gain).clamp(0.0, 1.0);
            let high = (snapshot.level * row.high_gain).clamp(0.0, 1.0);
            if low > 0.0 || high > 0.0 {
                motors.set_haptics(row.device, low, high, LEASE_SECONDS);
                row.moving = true;
            } else if row.moving {
                motors.stop_haptics(row.device);
                row.moving = false;
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/output_haptics.rs"]
mod tests;
