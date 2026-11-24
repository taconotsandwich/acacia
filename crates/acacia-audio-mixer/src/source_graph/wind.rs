//! A seeded wind or woosh source: white noise through a band that follows speed.

use acacia_audio_core::WaveformInternal;
use std::f64::consts::PI;

use serde::{Deserialize, Serialize};

use acacia_audio_core::Waveform;
use acacia_audio_effects::DspSnapshotError;

const SMOOTHING_SECONDS: f64 = 0.02;
const GUST_HZ: f64 = 2.0;
test_access! {
/// RMS at full speed and full intensity.
const FULL_LEVEL: f64 = 0.2;
}

test_access! {
/// The share of `FULL_LEVEL` left at speed zero.
const STILL_LEVEL: f64 = 0.35;
}

const NOISE_VARIANCE: f64 = 1.0 / 3.0;

/// `speed` and `intensity` are where the value pins of the same name start, and
/// what they stay at when nothing drives them. Speed moves the band from
/// `low_hz` to `high_hz` and raises the level; `turbulence` wanders the band by
/// up to that many octaves. A seed of zero renders as a seed of one.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WindOptions {
    pub seed: u32,
    pub speed: f32,
    pub intensity: f32,
    pub low_hz: f32,
    pub high_hz: f32,
    pub q: f32,
    pub turbulence: f32,
}

impl Default for WindOptions {
    fn default() -> Self {
        Self {
            seed: 0x9E37_79B9,
            speed: 0.5,
            intensity: 1.0,
            low_hz: 200.0,
            high_hz: 4000.0,
            q: 1.0,
            turbulence: 0.3,
        }
    }
}

impl WindOptions {
    /// The field at fault and why, for the graph's own error.
    pub(super) fn problem(self) -> Option<(&'static str, &'static str)> {
        let unit = |value: f32| (0.0..=1.0).contains(&value);
        if !unit(self.speed) {
            Some(("speed", "speed must be within 0..=1"))
        } else if !unit(self.intensity) {
            Some(("intensity", "intensity must be within 0..=1"))
        } else if !self.low_hz.is_finite() || self.low_hz <= 0.0 {
            Some(("low_hz", "low_hz must be finite and positive"))
        } else if !self.high_hz.is_finite() || self.high_hz < self.low_hz {
            Some(("high_hz", "high_hz must be finite and at least low_hz"))
        } else if !(0.1..=20.0).contains(&self.q) {
            Some(("q", "q must be within 0.1..=20"))
        } else if !unit(self.turbulence) {
            Some(("turbulence", "turbulence must be within 0..=1"))
        } else {
            None
        }
    }
}
test_access! {

/// What a checkpoint keeps; the coefficients follow from the options and rate.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct WindState {
#[cfg(feature="test-support")]
    pub noise: u32,
#[cfg(not(feature="test-support"))]
    noise: u32,
    gust: f64,
#[cfg(feature="test-support")]
    pub speed: f64,
#[cfg(not(feature="test-support"))]
    speed: f64,
#[cfg(feature="test-support")]
    pub intensity: f64,
#[cfg(not(feature="test-support"))]
    intensity: f64,
#[cfg(feature="test-support")]
    pub band: f64,
#[cfg(not(feature="test-support"))]
    band: f64,
    low: f64,
}
}

test_access! {

#[derive(Debug, Clone, Copy)]
pub(crate) struct Wind {
    options: WindOptions,
    rate: f64,
    smoothing: f64,
    gust_coefficient: f64,
    gust_scale: f64,
    state: WindState,
}
}

impl Wind {
    test_access! {
        pub(crate) fn new(options: WindOptions, rate: u32) -> Self {
            let rate = f64::from(rate);
            let gust_coefficient = 1.0 - (-2.0 * PI * GUST_HZ / rate).exp();
            Self {
                options,
                rate,
                smoothing: 1.0 - (-1.0 / (SMOOTHING_SECONDS * rate)).exp(),
                gust_coefficient,
                // A one-pole leaves a/(2-a) of its input's variance. Half a unit of
                // deviation keeps nearly every gust inside the clamp below.
                gust_scale: 0.5
                    * ((2.0 - gust_coefficient) / (gust_coefficient * NOISE_VARIANCE)).sqrt(),
                state: WindState {
                    noise: options.seed.max(1),
                    gust: 0.0,
                    speed: f64::from(options.speed),
                    intensity: f64::from(options.intensity),
                    band: 0.0,
                    low: 0.0,
                },
            }
        }
    }

    test_access! {

        /// One sample. A drained source fades on the intensity smoother, without a
        /// click and without waiting for the tail to end.
        pub(crate) fn sample(
            &mut self,
            speed: f32,
            intensity: f32,
            playback_rate: f32,
            draining: bool,
        ) -> f32 {
            let state = &mut self.state;
            state.speed += self.smoothing * (unit(speed, state.speed) - state.speed);
            let intensity = if draining {
                0.0
            } else {
                unit(intensity, state.intensity)
            };
            state.intensity += self.smoothing * (intensity - state.intensity);

            let input = Waveform::Noise.sample(0.0, &mut state.noise);
            let draw = Waveform::Noise.sample(0.0, &mut state.noise);
            state.gust += self.gust_coefficient * (draw - state.gust);
            let gust = (state.gust * self.gust_scale).clamp(-1.0, 1.0);

            let low = f64::from(self.options.low_hz);
            let high = f64::from(self.options.high_hz);
            let wander = 2f64.powf(f64::from(self.options.turbulence) * gust);
            let center = (low * (high / low).powf(state.speed) * wander * f64::from(playback_rate))
                .max(1.0)
                .min(self.rate * 0.49);

            // A topology-preserving state variable filter, stable while its center
            // moves every sample. `k * v1` is the band-pass with a peak of one.
            let g = (PI * center / self.rate).tan();
            let k = 1.0 / f64::from(self.options.q);
            let a1 = 1.0 / (1.0 + g * (g + k));
            let a2 = g * a1;
            let a3 = g * a2;
            let v3 = input - state.low;
            let v1 = a1 * state.band + a2 * v3;
            let v2 = state.low + a2 * state.band + a3 * v3;
            state.band = 2.0 * v1 - state.band;
            state.low = 2.0 * v2 - state.low;

            // That band-pass is half of one minus an all-pass, which makes its
            // white noise power gain exactly `g * k * a1`, so the level below is the
            // output's RMS wherever the band sits.
            let rms = (NOISE_VARIANCE * g * k * a1).sqrt();
            let level =
                state.intensity * FULL_LEVEL * (STILL_LEVEL + (1.0 - STILL_LEVEL) * state.speed);
            (k * v1 / rms * level) as f32
        }
    }

    pub(crate) fn options(&self) -> WindOptions {
        self.options
    }
    test_access! {

        pub(crate) fn state(&self) -> WindState {
            self.state
        }
    }
    test_access! {


        pub(crate) fn restore(&mut self, state: WindState) -> Result<(), DspSnapshotError> {
            let values = [
                state.gust,
                state.speed,
                state.intensity,
                state.band,
                state.low,
            ];
            if state.noise == 0
                || values.iter().any(|value| !value.is_finite())
                || !(0.0..=1.0).contains(&state.speed)
                || !(0.0..=1.0).contains(&state.intensity)
            {
                return Err(DspSnapshotError::InvalidState);
            }
            self.state = state;
            Ok(())
        }
    }
}

/// A driven value within 0..=1; anything not finite holds the current one.
fn unit(value: f32, current: f64) -> f64 {
    if value.is_finite() {
        f64::from(value.clamp(0.0, 1.0))
    } else {
        current
    }
}
