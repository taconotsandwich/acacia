use std::sync::atomic::{AtomicU64, Ordering};

use acacia_audio_core::AudioError;

/// Smoothly adjust monitor resampling to follow independent device clocks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioInputDriftOptions {
    /// Maximum rate change in parts per million, from 1 to 10,000.
    pub max_correction_ppm: f32,
    /// Response time in seconds, from 0.1 to 60. Longer values reject more jitter.
    pub response_seconds: f32,
}

impl Default for AudioInputDriftOptions {
    fn default() -> Self {
        Self {
            max_correction_ppm: 1000.0,
            response_seconds: 2.0,
        }
    }
}

impl AudioInputDriftOptions {}

/// Last render block's correction and queue depth, at the device rate.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AudioInputDriftStatus {
    pub correction_ppm: f32,
    pub buffered_frames: u32,
    pub target_frames: u32,
    /// The correction reached its configured bound; the clock mismatch or
    /// queue disturbance can exceed what this configuration can follow.
    pub limited: bool,
}
test_access! {

#[derive(Debug)]
pub(crate) struct DriftMeter {
    pub(crate) options: AudioInputDriftOptions,
    pub(crate) target_frames: u32,
    snapshot: AtomicU64,
}
}

impl DriftMeter {
    test_access! {
        pub(crate) fn new(options: AudioInputDriftOptions, target_frames: u32) -> Self {
            Self {
                options,
                target_frames,
                snapshot: AtomicU64::new(0),
            }
        }
    }

    test_access! {

        pub(crate) fn publish(&self, correction_ppm: f32, buffered_frames: usize) {
            let buffered = buffered_frames.min(u32::MAX as usize) as u64;
            self.snapshot.store(
                (buffered << 32) | u64::from(correction_ppm.to_bits()),
                Ordering::Release,
            );
        }
    }

    test_access! {

        pub(crate) fn read(&self) -> AudioInputDriftStatus {
            let snapshot = self.snapshot.load(Ordering::Acquire);
            let correction_ppm = f32::from_bits(snapshot as u32);
            AudioInputDriftStatus {
                correction_ppm,
                buffered_frames: (snapshot >> 32) as u32,
                target_frames: self.target_frames,
                limited: correction_ppm.abs() >= self.options.max_correction_ppm * 0.999,
            }
        }
    }
}
test_access! {

#[derive(Clone, Default)]
pub(crate) struct DriftController {
    filtered_error: f64,
    integral_ppm: f64,
    correction_ppm: f64,
    next_sample: Option<u64>,
}
}

impl DriftController {
    test_access! {
        pub(crate) fn update(
            &mut self,
            meter: &DriftMeter,
            queued: usize,
            source_rate: u32,
            frames: usize,
            output_rate: u32,
            dsp_sample: u64,
        ) -> f64 {
            if self.next_sample.is_some_and(|next| next != dsp_sample) {
                *self = Self::default();
            }
            self.next_sample = Some(dsp_sample.saturating_add(frames as u64));
            let dt = frames as f64 / f64::from(output_rate);
            let response = f64::from(meter.options.response_seconds);
            let limit = f64::from(meter.options.max_correction_ppm);
            let error = (queued as f64 - f64::from(meter.target_frames)) / f64::from(source_rate);
            self.filtered_error += dt / (response * 0.25 + dt) * (error - self.filtered_error);
            let proportional = self.filtered_error * 1_000_000.0 / response;
            let increment = self.filtered_error * dt * 1_000_000.0 / (response * response);
            let requested = proportional + self.integral_ppm;
            if requested.abs() < limit || requested.signum() != increment.signum() {
                self.integral_ppm = (self.integral_ppm + increment).clamp(-limit, limit);
            }
            let desired = (proportional + self.integral_ppm).clamp(-limit, limit);
            let slew = limit * dt / response;
            self.correction_ppm += (desired - self.correction_ppm).clamp(-slew, slew);
            self.correction_ppm
        }
    }
}

pub trait AudioInputDriftOptionsInternal: Sized {
    fn validate(self) -> Result<(), AudioError>;
}

impl AudioInputDriftOptionsInternal for AudioInputDriftOptions {
    fn validate(self) -> Result<(), AudioError> {
        if !self.max_correction_ppm.is_finite()
            || !(1.0..=10_000.0).contains(&self.max_correction_ppm)
        {
            return Err(AudioError::InvalidParameter {
                name: "max_correction_ppm",
                reason: "must be finite and in 1..=10000",
            });
        }
        if !self.response_seconds.is_finite() || !(0.1..=60.0).contains(&self.response_seconds) {
            return Err(AudioError::InvalidParameter {
                name: "response_seconds",
                reason: "must be finite and in 0.1..=60",
            });
        }
        Ok(())
    }
}
