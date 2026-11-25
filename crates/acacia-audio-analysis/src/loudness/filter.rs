//! The filters BS.1770 measures through: the K-weighting that makes the
//! reading follow hearing, and the interpolator that finds peaks between
//! samples.

use std::f64::consts::PI;
test_access! {

/// A second-order section in transposed direct form II.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Biquad {
    #[cfg(feature = "test-support")]
    pub b: [f64; 3],
    #[cfg(not(feature = "test-support"))]
    pub(crate) b: [f64; 3],
    #[cfg(feature = "test-support")]
    /// Feedback from one and from two samples back.
    pub a: [f64; 2],
    #[cfg(not(feature = "test-support"))]
    /// Feedback from one and from two samples back.
    pub(crate) a: [f64; 2],
}
}

impl Biquad {
    fn process(&self, state: &mut [f64; 2], input: f64) -> f64 {
        let output = self.b[0] * input + state[0];
        state[0] = self.b[1] * input - self.a[0] * output + state[1];
        state[1] = self.b[2] * input - self.a[1] * output;
        output
    }
}
test_access! {

/// The two stages of the K-weighting for one sample rate: a shelf that
/// lifts the treble by 4 dB, as a head does, then a high-pass that drops
/// what is too low to sound loud.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct KWeighting {
#[cfg(feature="test-support")]
    pub shelf: Biquad,
#[cfg(not(feature="test-support"))]
    pub(crate) shelf: Biquad,
#[cfg(feature="test-support")]
    pub high_pass: Biquad,
#[cfg(not(feature="test-support"))]
    pub(crate) high_pass: Biquad,
}
}

impl KWeighting {
    pub(super) fn valid(&self) -> bool {
        [self.shelf, self.high_pass].iter().all(|filter| {
            filter
                .b
                .iter()
                .chain(&filter.a)
                .all(|value| value.is_finite())
        })
    }
    test_access! {

        /// The stages for `sample_rate`, from the analog prototypes behind the
        /// coefficients BS.1770-4 tabulates for 48 kHz.
        pub(crate) fn new(sample_rate: u32) -> Self {
            let rate = f64::from(sample_rate.max(1));
            let shelf = {
                let f0 = 1_681.974_450_955_533;
                let gain_db = 3.999_843_853_973_347;
                let q = 0.707_175_236_955_419_6;
                let k = (PI * f0 / rate).tan();
                let vh = 10.0_f64.powf(gain_db / 20.0);
                let vb = vh.powf(0.499_666_774_154_541_6);
                let a0 = 1.0 + k / q + k * k;
                Biquad {
                    b: [
                        (vh + vb * k / q + k * k) / a0,
                        2.0 * (k * k - vh) / a0,
                        (vh - vb * k / q + k * k) / a0,
                    ],
                    a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
                }
            };
            let high_pass = {
                let f0 = 38.135_470_876_024_44;
                let q = 0.500_327_037_323_877_3;
                let k = (PI * f0 / rate).tan();
                let a0 = 1.0 + k / q + k * k;
                Biquad {
                    b: [1.0, -2.0, 1.0],
                    a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
                }
            };
            Self { shelf, high_pass }
        }
    }

    pub(crate) fn process(&self, state: &mut KState, input: f64) -> f64 {
        let shelved = self.shelf.process(&mut state.shelf, input);
        self.high_pass.process(&mut state.high_pass, shelved)
    }
}
test_access! {

/// One channel's memory of the two stages.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct KState {
    shelf: [f64; 2],
    high_pass: [f64; 2],
}
}

impl KState {
    pub(super) fn valid(&self) -> bool {
        self.shelf
            .iter()
            .chain(&self.high_pass)
            .all(|value| value.is_finite())
    }
}

/// Taps of the interpolating filter.
const TAPS: usize = 49;
/// The most phases, at four times oversampling.
const MAX_FACTOR: usize = 4;
/// The most taps one phase holds, at twice oversampling.
const MAX_PHASE_TAPS: usize = TAPS.div_ceil(2);

/// The oversampling BS.1770 asks for: four times up to 48 kHz, twice up
/// to 96 kHz, none above.
fn factor_for(sample_rate: u32) -> usize {
    if sample_rate < 96_000 {
        4
    } else if sample_rate < 192_000 {
        2
    } else {
        1
    }
}
test_access! {

/// A windowed-sinc interpolator that raises the rate by a small factor to
/// read the peaks the sample grid straddles, after BS.1770-4 Annex 2. The
/// taps are split by phase so each input sample costs one pass over them.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) struct TruePeak {
    factor: usize,
    /// Samples of history a phase reaches back over.
    delay: usize,
    taps: [[f32; MAX_PHASE_TAPS]; MAX_FACTOR],
    phase_taps: [usize; MAX_FACTOR],
}
}

impl TruePeak {
    pub(super) fn valid(&self, sample_rate: u32) -> bool {
        self.factor == factor_for(sample_rate)
            && self.delay == TAPS.div_ceil(self.factor)
            && self.phase_taps.iter().enumerate().all(|(phase, count)| {
                *count
                    == if self.factor > 1 && phase < self.factor {
                        (TAPS - phase).div_ceil(self.factor)
                    } else {
                        0
                    }
            })
            && self.taps.iter().flatten().all(|value| value.is_finite())
    }

    pub(super) fn valid_history(&self, history: &PeakHistory) -> bool {
        history.head < self.delay
            && history.head < history.samples.len()
            && history.samples.iter().all(|value| value.is_finite())
    }
    test_access! {

        pub(crate) fn new(sample_rate: u32) -> Self {
            let factor = factor_for(sample_rate);
            let mut taps = [[0.0; MAX_PHASE_TAPS]; MAX_FACTOR];
            let mut phase_taps = [0; MAX_FACTOR];
            if factor > 1 {
                for j in 0..TAPS {
                    let m = j as f64 - (TAPS - 1) as f64 / 2.0;
                    let x = m * PI / factor as f64;
                    let sinc = if x.abs() > f64::EPSILON {
                        x.sin() / x
                    } else {
                        1.0
                    };
                    let hann = 0.5 - 0.5 * (2.0 * PI * j as f64 / (TAPS - 1) as f64).cos();
                    taps[j % factor][j / factor] = (sinc * hann) as f32;
                    phase_taps[j % factor] = j / factor + 1;
                }
            }
            Self {
                factor,
                delay: TAPS.div_ceil(factor),
                taps,
                phase_taps,
            }
        }
    }

    test_access! {

        /// Push one sample of a channel and return the highest absolute value
        /// the interpolation yields at this step.
        pub(crate) fn push(&self, history: &mut PeakHistory, sample: f32) -> f32 {
            if self.factor == 1 {
                return sample.abs();
            }
            history.samples[history.head] = sample;
            let mut peak = 0.0_f32;
            for (phase, taps) in self.taps.iter().enumerate().take(self.factor) {
                let mut value = 0.0_f32;
                for (back, tap) in taps.iter().enumerate().take(self.phase_taps[phase]) {
                    let index = (history.head + self.delay - back) % self.delay;
                    value += tap * history.samples[index];
                }
                peak = peak.max(value.abs());
            }
            history.head = (history.head + 1) % self.delay;
            peak
        }
    }

    pub(crate) fn finish(&self, history: &mut PeakHistory) -> f32 {
        (0..self.delay)
            .map(|_| self.push(history, 0.0))
            .fold(0.0, f32::max)
    }
}
test_access! {

/// One channel's recent samples.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) struct PeakHistory {
    samples: [f32; MAX_PHASE_TAPS],
    head: usize,
}
}

impl Default for PeakHistory {
    fn default() -> Self {
        Self {
            samples: [0.0; MAX_PHASE_TAPS],
            head: 0,
        }
    }
}
