//! The RBJ Audio EQ Cookbook filters on one transposed direct form II core.
//! Each response is a `FilterMode` marker; `Filter<M>` holds the parameters,
//! the coefficients and the per-channel state, and recomputes the
//! coefficients only when a parameter or the sample rate changes.

use std::f32::consts::{FRAC_1_SQRT_2, TAU};
use std::marker::PhantomData;

use super::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectProcessor, AudioProcessorSnapshotError, MAX_CHANNELS,
    clamp_param, defaults, flush_non_finite, input_samples, snapshot,
};

pub type LowPass = Filter<LowPassMode>;
pub type HighPass = Filter<HighPassMode>;
pub type BandPass = Filter<BandPassMode>;
pub type Notch = Filter<NotchMode>;
pub type LowShelf = Filter<LowShelfMode>;
pub type HighShelf = Filter<HighShelfMode>;
pub type Peaking = Filter<PeakingMode>;

const FILTER_Q_INDEX: usize = 1;
const SHELF_GAIN_DB_INDEX: usize = 1;
const PEAKING_GAIN_DB_INDEX: usize = 2;
const Q_PARAM: AudioEffectParameterInfo = AudioEffectParameterInfo::new("q", 0.1, 20.0, FRAC_1_SQRT_2);
const GAIN_DB_PARAM: AudioEffectParameterInfo = AudioEffectParameterInfo::new("gain_db", -24.0, 24.0, 0.0);

const fn cutoff_param(default: f32) -> AudioEffectParameterInfo {
    AudioEffectParameterInfo::new("cutoff", 10.0, 20_000.0, default)
}

/// Scalar precision supported by [`step_tdf2`].
pub trait BiquadScalar: Copy {
    fn step_tdf2(b: [Self; 3], a: [Self; 2], state: &mut [Self; 2], input: Self) -> Self;
}

impl BiquadScalar for f32 {
    #[inline(always)]
    fn step_tdf2(b: [Self; 3], a: [Self; 2], state: &mut [Self; 2], input: Self) -> Self {
        let output = b[0] * input + state[0];
        state[0] = b[1] * input - a[0] * output + state[1];
        state[1] = b[2] * input - a[1] * output;
        output
    }
}

impl BiquadScalar for f64 {
    #[inline(always)]
    fn step_tdf2(b: [Self; 3], a: [Self; 2], state: &mut [Self; 2], input: Self) -> Self {
        let output = b[0] * input + state[0];
        state[0] = b[1] * input - a[0] * output + state[1];
        state[1] = b[2] * input - a[1] * output;
        output
    }
}

/// Evaluate one sample of a second-order IIR section in transposed direct form II.
#[inline(always)]
pub fn step_tdf2<T: BiquadScalar>(b: [T; 3], a: [T; 2], state: &mut [T; 2], input: T) -> T {
    T::step_tdf2(b, a, state, input)
}

/// Cookbook coefficients with `a0` divided out.
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Coefficients {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Coefficients {
    pub fn normalized(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Self {
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }
}

/// One cookbook response. `coefficients` receives the cookbook intermediates:
/// `cos_w0` for the cutoff, `alpha` for Q or a unity shelf slope and
/// `amplitude` (`10^(gain_db / 40)`) for the shelves and the peak.
pub trait FilterMode: Send + 'static {
    const KIND: AudioEffectKind;
    const PARAMS: &'static [AudioEffectParameterInfo];
    const Q_INDEX: Option<usize>;
    const GAIN_DB_INDEX: Option<usize>;
    fn coefficients(cos_w0: f32, alpha: f32, amplitude: f32) -> Coefficients;
}

pub struct Filter<M: FilterMode> {
    values: [f32; 3],
    sample_rate: u32,
    coefficients: Coefficients,
    state: [[f32; 2]; MAX_CHANNELS],
    mode: PhantomData<M>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct FilterState<S> {
    values: [f32; 3],
    sample_rate: u32,
    coefficients: Coefficients,
    state: S,
}

impl<M: FilterMode> Filter<M> {
    pub const CUTOFF: usize = 0;
    pub const PARAMS: &'static [AudioEffectParameterInfo] = M::PARAMS;

    pub(super) fn snapshot_state(&self) -> FilterState<&[[f32; 2]]> {
        FilterState {
            values: self.values,
            sample_rate: self.sample_rate,
            coefficients: self.coefficients,
            state: self.state.as_slice(),
        }
    }

    pub(super) fn from_snapshot_state(saved: FilterState<Vec<[f32; 2]>>) -> Result<Self, AudioProcessorSnapshotError> {
        let state =
            <[[f32; 2]; MAX_CHANNELS]>::try_from(saved.state).map_err(|_| AudioProcessorSnapshotError::InvalidState)?;
        let c = saved.coefficients;
        if !snapshot::parameters(&saved.values, M::PARAMS)
            || ![c.b0, c.b1, c.b2, c.a1, c.a2].iter().all(|value| value.is_finite())
            || !state.iter().flatten().all(|value| value.is_finite())
        {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        Ok(Self {
            values: saved.values,
            sample_rate: saved.sample_rate,
            coefficients: saved.coefficients,
            state,
            mode: PhantomData,
        })
    }

    pub fn new(sample_rate: u32) -> Self {
        let mut filter = Self {
            values: defaults(M::PARAMS),
            sample_rate,
            coefficients: Coefficients::default(),
            state: [[0.0; 2]; MAX_CHANNELS],
            mode: PhantomData,
        };
        filter.recompute();
        filter
    }

    fn recompute(&mut self) {
        let sample_rate = self.sample_rate.max(1) as f32;
        // Past Nyquist the cookbook's sine flips sign and the filter goes
        // unstable, so a cutoff the rate cannot represent lands just below it.
        let cutoff = self.values[Self::CUTOFF].min(0.49 * sample_rate);
        let (sin_w0, cos_w0) = (TAU * cutoff / sample_rate).sin_cos();
        let q = M::Q_INDEX.map_or(FRAC_1_SQRT_2, |index| self.values[index]);
        let gain_db = M::GAIN_DB_INDEX.map_or(0.0, |index| self.values[index]);
        let alpha = sin_w0 / (2.0 * q);
        let amplitude = 10f32.powf(gain_db / 40.0);
        self.coefficients = M::coefficients(cos_w0, alpha, amplitude);
    }
}

impl Filter<LowPassMode> {
    pub const Q: usize = FILTER_Q_INDEX;
}

impl Filter<HighPassMode> {
    pub const Q: usize = FILTER_Q_INDEX;
}

impl Filter<BandPassMode> {
    pub const Q: usize = FILTER_Q_INDEX;
}

impl Filter<NotchMode> {
    pub const Q: usize = FILTER_Q_INDEX;
}

impl Filter<LowShelfMode> {
    pub const GAIN_DB: usize = SHELF_GAIN_DB_INDEX;
}

impl Filter<HighShelfMode> {
    pub const GAIN_DB: usize = SHELF_GAIN_DB_INDEX;
}

impl Filter<PeakingMode> {
    pub const Q: usize = FILTER_Q_INDEX;
    pub const GAIN_DB: usize = PEAKING_GAIN_DB_INDEX;

    pub(super) fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub(super) fn is_idle(&self) -> bool {
        self.state.iter().flatten().all(|value| *value == 0.0)
    }

    /// At zero gain the numerator equals the denominator, so an idle band
    /// passes every sample through.
    pub(super) fn is_transparent(&self) -> bool {
        self.values[Self::GAIN_DB] == 0.0 && self.is_idle()
    }
}

impl<M: FilterMode> AudioEffectProcessor for Filter<M> {
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), self.snapshot_state())
    }

    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), self.snapshot_state(), output)
    }

    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        *self = Self::from_snapshot_state(snapshot::read(self.kind(), input)?)?;
        Ok(())
    }

    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        sample_rate: u32,
        _sidechain: Option<crate::effects::AudioEffectSidechain<'_>>,
    ) {
        let Some(samples) = input_samples(buffer, frames, channels) else {
            return;
        };
        if sample_rate != self.sample_rate {
            self.sample_rate = sample_rate;
            self.recompute();
        }
        let c = self.coefficients;
        for frame in samples.chunks_exact_mut(channels) {
            for (state, sample) in self.state.iter_mut().zip(frame.iter_mut()) {
                let x = *sample;
                let mut next = *state;
                let y = step_tdf2([c.b0, c.b1, c.b2], [c.a1, c.a2], &mut next, x);
                if y.is_finite() && next[0].is_finite() && next[1].is_finite() {
                    *state = next;
                    *sample = y;
                } else {
                    *state = [0.0; 2];
                    *sample = 0.0;
                }
            }
        }
        flush_non_finite(samples);
    }

    fn reset(&mut self) {
        self.state = [[0.0; 2]; MAX_CHANNELS];
    }

    fn tail_samples(&self) -> usize {
        0
    }

    fn set_param(&mut self, index: usize, value: crate::effects::AudioEffectParameterValue<'_>) -> bool {
        let Some(value) = clamp_param(M::PARAMS, index, value) else {
            return false;
        };
        self.values[index] = value;
        self.recompute();
        true
    }

    fn param(&self, index: usize) -> Option<crate::effects::AudioEffectParameterValue<'_>> {
        (M::PARAMS.get(index).map(|_| self.values[index])).map(Into::into)
    }

    fn params(&self) -> &'static [AudioEffectParameterInfo] {
        M::PARAMS
    }

    fn name(&self) -> &'static str {
        crate::engine::effect_name(M::KIND)
    }

    fn kind(&self) -> AudioEffectKind {
        M::KIND
    }
}

pub struct LowPassMode;

impl FilterMode for LowPassMode {
    const KIND: AudioEffectKind = AudioEffectKind::LowPass;
    const PARAMS: &'static [AudioEffectParameterInfo] = &[cutoff_param(1000.0), Q_PARAM];
    const Q_INDEX: Option<usize> = Some(FILTER_Q_INDEX);
    const GAIN_DB_INDEX: Option<usize> = None;

    fn coefficients(cos_w0: f32, alpha: f32, _amplitude: f32) -> Coefficients {
        let b1 = 1.0 - cos_w0;
        Coefficients::normalized(b1 / 2.0, b1, b1 / 2.0, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha)
    }
}

pub struct HighPassMode;

impl FilterMode for HighPassMode {
    const KIND: AudioEffectKind = AudioEffectKind::HighPass;
    const PARAMS: &'static [AudioEffectParameterInfo] = &[cutoff_param(100.0), Q_PARAM];
    const Q_INDEX: Option<usize> = Some(FILTER_Q_INDEX);
    const GAIN_DB_INDEX: Option<usize> = None;

    fn coefficients(cos_w0: f32, alpha: f32, _amplitude: f32) -> Coefficients {
        let b0 = (1.0 + cos_w0) / 2.0;
        Coefficients::normalized(b0, -2.0 * b0, b0, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha)
    }
}

pub struct BandPassMode;

impl FilterMode for BandPassMode {
    const KIND: AudioEffectKind = AudioEffectKind::BandPass;
    const PARAMS: &'static [AudioEffectParameterInfo] = &[cutoff_param(1000.0), Q_PARAM];
    const Q_INDEX: Option<usize> = Some(FILTER_Q_INDEX);
    const GAIN_DB_INDEX: Option<usize> = None;

    fn coefficients(cos_w0: f32, alpha: f32, _amplitude: f32) -> Coefficients {
        Coefficients::normalized(alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha)
    }
}

pub struct NotchMode;

impl FilterMode for NotchMode {
    const KIND: AudioEffectKind = AudioEffectKind::Notch;
    const PARAMS: &'static [AudioEffectParameterInfo] = &[cutoff_param(1000.0), Q_PARAM];
    const Q_INDEX: Option<usize> = Some(FILTER_Q_INDEX);
    const GAIN_DB_INDEX: Option<usize> = None;

    fn coefficients(cos_w0: f32, alpha: f32, _amplitude: f32) -> Coefficients {
        Coefficients::normalized(1.0, -2.0 * cos_w0, 1.0, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha)
    }
}

pub struct LowShelfMode;

impl FilterMode for LowShelfMode {
    const KIND: AudioEffectKind = AudioEffectKind::LowShelf;
    const PARAMS: &'static [AudioEffectParameterInfo] = &[cutoff_param(200.0), GAIN_DB_PARAM];
    const Q_INDEX: Option<usize> = None;
    const GAIN_DB_INDEX: Option<usize> = Some(SHELF_GAIN_DB_INDEX);

    fn coefficients(cos_w0: f32, alpha: f32, amplitude: f32) -> Coefficients {
        let plus = amplitude + 1.0;
        let minus = amplitude - 1.0;
        let shelf = 2.0 * amplitude.sqrt() * alpha;
        Coefficients::normalized(
            amplitude * (plus - minus * cos_w0 + shelf),
            2.0 * amplitude * (minus - plus * cos_w0),
            amplitude * (plus - minus * cos_w0 - shelf),
            plus + minus * cos_w0 + shelf,
            -2.0 * (minus + plus * cos_w0),
            plus + minus * cos_w0 - shelf,
        )
    }
}

pub struct HighShelfMode;

impl FilterMode for HighShelfMode {
    const KIND: AudioEffectKind = AudioEffectKind::HighShelf;
    const PARAMS: &'static [AudioEffectParameterInfo] = &[cutoff_param(4000.0), GAIN_DB_PARAM];
    const Q_INDEX: Option<usize> = None;
    const GAIN_DB_INDEX: Option<usize> = Some(SHELF_GAIN_DB_INDEX);

    fn coefficients(cos_w0: f32, alpha: f32, amplitude: f32) -> Coefficients {
        let plus = amplitude + 1.0;
        let minus = amplitude - 1.0;
        let shelf = 2.0 * amplitude.sqrt() * alpha;
        Coefficients::normalized(
            amplitude * (plus + minus * cos_w0 + shelf),
            -2.0 * amplitude * (minus + plus * cos_w0),
            amplitude * (plus + minus * cos_w0 - shelf),
            plus - minus * cos_w0 + shelf,
            2.0 * (minus - plus * cos_w0),
            plus - minus * cos_w0 - shelf,
        )
    }
}

pub struct PeakingMode;

impl FilterMode for PeakingMode {
    const KIND: AudioEffectKind = AudioEffectKind::Peaking;
    const PARAMS: &'static [AudioEffectParameterInfo] = &[cutoff_param(1000.0), Q_PARAM, GAIN_DB_PARAM];
    const Q_INDEX: Option<usize> = Some(FILTER_Q_INDEX);
    const GAIN_DB_INDEX: Option<usize> = Some(PEAKING_GAIN_DB_INDEX);

    fn coefficients(cos_w0: f32, alpha: f32, amplitude: f32) -> Coefficients {
        Coefficients::normalized(
            1.0 + alpha * amplitude,
            -2.0 * cos_w0,
            1.0 - alpha * amplitude,
            1.0 + alpha / amplitude,
            -2.0 * cos_w0,
            1.0 - alpha / amplitude,
        )
    }
}

#[cfg(test)]
#[path = "../tests/effects/biquad/mod.rs"]
mod tests;
