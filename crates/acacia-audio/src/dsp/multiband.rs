//! Three-band dynamics with fourth-order Linkwitz–Riley crossovers.
//! The low band receives the upper crossover's all-pass response so the
//! three bands sum flat at unity gain. Optional lookahead delays the program
//! bands while the linked detectors analyze the current input.

use super::{
    DspEffect, DspEffectKind, DspParam, DspSnapshotError, HighPass, LowPass, MAX_CHANNELS,
    clamp_param, db_to_gain, defaults, flush_non_finite, gain_to_db, input_samples,
    smoothing_coefficient, snapshot,
};

mod config;
mod lookahead;
mod state;
pub use config::DynamicsBandConfig;

/// Ratios above one compress, and ratios below one expand. Above the upper
/// threshold compression reduces gain; below the lower threshold it raises
/// gain. Dynamics gain is bounded to -96..=36 dB before band makeup gain.
/// Attack/release times settle the linked peak envelope to within 0.1%.
/// Requested crossover frequencies are sorted and limited below Nyquist;
/// each effective lower threshold is limited to its upper threshold.
pub struct MultibandDynamics {
    values: [f32; 24],
    lookahead: lookahead::Lookahead,
    sample_rate: u32,
    channels: usize,
    lower: Crossover,
    upper: Crossover,
    low_phase: Crossover,
    envelopes: [f32; 3],
    attack: [f32; 3],
    release: [f32; 3],
}

impl MultibandDynamics {
    pub const LOW_CROSSOVER_HZ: usize = 0;
    pub const HIGH_CROSSOVER_HZ: usize = 1;
    pub const LOW_UPPER_THRESHOLD_DB: usize = 2;
    pub const LOW_UPPER_RATIO: usize = 3;
    pub const LOW_LOWER_THRESHOLD_DB: usize = 4;
    pub const LOW_LOWER_RATIO: usize = 5;
    pub const LOW_ATTACK_MS: usize = 6;
    pub const LOW_RELEASE_MS: usize = 7;
    pub const LOW_GAIN_DB: usize = 8;
    pub const MID_UPPER_THRESHOLD_DB: usize = 9;
    pub const MID_UPPER_RATIO: usize = 10;
    pub const MID_LOWER_THRESHOLD_DB: usize = 11;
    pub const MID_LOWER_RATIO: usize = 12;
    pub const MID_ATTACK_MS: usize = 13;
    pub const MID_RELEASE_MS: usize = 14;
    pub const MID_GAIN_DB: usize = 15;
    pub const HIGH_UPPER_THRESHOLD_DB: usize = 16;
    pub const HIGH_UPPER_RATIO: usize = 17;
    pub const HIGH_LOWER_THRESHOLD_DB: usize = 18;
    pub const HIGH_LOWER_RATIO: usize = 19;
    pub const HIGH_ATTACK_MS: usize = 20;
    pub const HIGH_RELEASE_MS: usize = 21;
    pub const HIGH_GAIN_DB: usize = 22;
    pub const LOOKAHEAD_MS: usize = 23;
    pub const PARAMS: &'static [DspParam] = &[
        DspParam::new("low_crossover_hz", 10.0, 20_000.0, 200.0),
        DspParam::new("high_crossover_hz", 10.0, 20_000.0, 3000.0),
        DspParam::new("low_upper_threshold_db", -96.0, 24.0, -18.0),
        DspParam::new("low_upper_ratio", 0.125, 20.0, 1.0),
        DspParam::new("low_lower_threshold_db", -96.0, 24.0, -60.0),
        DspParam::new("low_lower_ratio", 0.125, 20.0, 1.0),
        DspParam::new("low_attack_ms", 0.0, 2000.0, 10.0),
        DspParam::new("low_release_ms", 0.0, 10_000.0, 100.0),
        DspParam::new("low_gain_db", -24.0, 24.0, 0.0),
        DspParam::new("mid_upper_threshold_db", -96.0, 24.0, -18.0),
        DspParam::new("mid_upper_ratio", 0.125, 20.0, 1.0),
        DspParam::new("mid_lower_threshold_db", -96.0, 24.0, -60.0),
        DspParam::new("mid_lower_ratio", 0.125, 20.0, 1.0),
        DspParam::new("mid_attack_ms", 0.0, 2000.0, 10.0),
        DspParam::new("mid_release_ms", 0.0, 10_000.0, 100.0),
        DspParam::new("mid_gain_db", -24.0, 24.0, 0.0),
        DspParam::new("high_upper_threshold_db", -96.0, 24.0, -18.0),
        DspParam::new("high_upper_ratio", 0.125, 20.0, 1.0),
        DspParam::new("high_lower_threshold_db", -96.0, 24.0, -60.0),
        DspParam::new("high_lower_ratio", 0.125, 20.0, 1.0),
        DspParam::new("high_attack_ms", 0.0, 2000.0, 10.0),
        DspParam::new("high_release_ms", 0.0, 10_000.0, 100.0),
        DspParam::new("high_gain_db", -24.0, 24.0, 0.0),
        DspParam::new("lookahead_ms", 0.0, lookahead::MAX_MS, 0.0),
    ];

    pub fn new(
        channels: usize,
        sample_rate: u32,
        memory: &crate::AudioMemory,
    ) -> Result<Self, crate::AudioError> {
        let mut effect = Self {
            values: defaults(Self::PARAMS),
            lookahead: lookahead::Lookahead::new(channels, sample_rate, memory)?,
            sample_rate,
            channels: 0,
            lower: Crossover::new(sample_rate),
            upper: Crossover::new(sample_rate),
            low_phase: Crossover::new(sample_rate),
            envelopes: [0.0; 3],
            attack: [0.0; 3],
            release: [0.0; 3],
        };
        effect.recompute();
        Ok(effect)
    }

    fn recompute(&mut self) {
        self.lookahead
            .set_delay(self.values[Self::LOOKAHEAD_MS], self.sample_rate);
        let low = self.values[0].min(self.values[1]);
        let high = self.values[0].max(self.values[1]);
        self.lower.set_cutoff(low);
        self.upper.set_cutoff(high);
        self.low_phase.set_cutoff(high);
        for band in 0..3 {
            let base = 2 + band * 7;
            self.attack[band] = smoothing_coefficient(self.values[base + 4], self.sample_rate);
            self.release[band] = smoothing_coefficient(self.values[base + 5], self.sample_rate);
        }
    }

    fn band_gain(&mut self, band: usize, samples: &[f32]) -> f32 {
        let peak = samples.iter().fold(0.0f32, |peak, x| peak.max(x.abs()));
        let coefficient = if peak > self.envelopes[band] {
            self.attack[band]
        } else {
            self.release[band]
        };
        self.envelopes[band] = coefficient * self.envelopes[band] + (1.0 - coefficient) * peak;
        let base = 2 + band * 7;
        let level = gain_to_db(self.envelopes[band]);
        let upper = self.values[base];
        let lower = self.values[base + 2].min(upper);
        let adjustment = if level > upper {
            (level - upper) * (self.values[base + 1].recip() - 1.0)
        } else if level < lower {
            (level - lower) * (self.values[base + 3].recip() - 1.0)
        } else {
            0.0
        };
        db_to_gain(adjustment.clamp(-96.0, 36.0) + self.values[base + 6])
    }
}

impl DspEffect for MultibandDynamics {
    fn snapshot_size(&self) -> Result<usize, DspSnapshotError> {
        snapshot::size(self.kind(), self.snapshot_state())
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, DspSnapshotError> {
        snapshot::write(self.kind(), self.snapshot_state(), output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        self.restore_state(input)
    }

    fn process(&mut self, buffer: &mut [f32], frames: usize, channels: usize, sample_rate: u32) {
        let Some(samples) = input_samples(buffer, frames, channels) else {
            return;
        };
        if self.sample_rate != sample_rate || self.channels != channels {
            self.sample_rate = sample_rate;
            self.channels = channels;
            self.reset();
            self.recompute();
        }
        let count = channels.min(self.lookahead.channels());
        for frame in samples.chunks_exact_mut(channels) {
            let (low, rest) = self.lower.split(&frame[..count], sample_rate);
            let (mid, high) = self.upper.split(&rest[..count], sample_rate);
            let (low_low, low_high) = self.low_phase.split(&low[..count], sample_rate);
            let mut low = [0.0; MAX_CHANNELS];
            for ch in 0..count {
                low[ch] = low_low[ch] + low_high[ch];
            }
            let peaks = self
                .lookahead
                .record([&low[..count], &mid[..count], &high[..count]]);
            let gains = [
                self.band_gain(0, &[peaks[0]]),
                self.band_gain(1, &[peaks[1]]),
                self.band_gain(2, &[peaks[2]]),
            ];
            self.lookahead.mix(gains, &mut frame[..count]);
        }
        flush_non_finite(samples);
    }

    fn reset(&mut self) {
        self.lower.reset();
        self.upper.reset();
        self.low_phase.reset();
        self.envelopes = [0.0; 3];
        self.lookahead.reset();
    }

    fn latency_frames(&self) -> usize {
        self.lookahead.frames()
    }

    fn tail_samples(&self) -> usize {
        self.tail_samples_with_params(&[])
    }

    fn tail_samples_with_params(&self, ranges: &[super::DspParamRange]) -> usize {
        // Bound the IIR decay conservatively to twenty periods of the lower
        // crossover. Dynamics may amplify that decay but generate no signal.
        let cutoff = self.values[0]
            .min(self.values[1])
            .min(0.49 * self.sample_rate.max(1) as f32);
        let delay = super::tail::bounds(
            Self::PARAMS,
            ranges,
            Self::LOOKAHEAD_MS,
            self.values[Self::LOOKAHEAD_MS],
        )
        .1;
        ((20.0 * self.sample_rate.max(1) as f32 / cutoff).ceil() as usize)
            .saturating_add(self.lookahead.delay_frames(delay, self.sample_rate))
    }

    fn set_param(&mut self, index: usize, value: crate::dsp::DspValue<'_>) -> bool {
        let Some(value) = clamp_param(Self::PARAMS, index, value) else {
            return false;
        };
        self.values[index] = value;
        self.recompute();
        true
    }

    fn param(&self, index: usize) -> Option<crate::dsp::DspValue<'_>> {
        (self.values.get(index).copied()).map(Into::into)
    }

    fn params(&self) -> &'static [DspParam] {
        Self::PARAMS
    }

    fn name(&self) -> &'static str {
        self.kind().name()
    }

    fn kind(&self) -> DspEffectKind {
        DspEffectKind::MultibandDynamics
    }
}

struct Crossover {
    low: [LowPass; 2],
    high: [HighPass; 2],
}

impl Crossover {
    fn new(rate: u32) -> Self {
        Self {
            low: std::array::from_fn(|_| LowPass::new(rate)),
            high: std::array::from_fn(|_| HighPass::new(rate)),
        }
    }

    fn set_cutoff(&mut self, hz: f32) {
        for filter in &mut self.low {
            filter.set_param(LowPass::CUTOFF, hz.into());
        }
        for filter in &mut self.high {
            filter.set_param(HighPass::CUTOFF, hz.into());
        }
    }

    fn split(&mut self, input: &[f32], rate: u32) -> ([f32; MAX_CHANNELS], [f32; MAX_CHANNELS]) {
        let channels = input.len();
        let mut low = [0.0; MAX_CHANNELS];
        let mut high = [0.0; MAX_CHANNELS];
        low[..channels].copy_from_slice(input);
        high[..channels].copy_from_slice(input);
        for filter in &mut self.low {
            filter.process(&mut low, 1, channels, rate);
        }
        for filter in &mut self.high {
            filter.process(&mut high, 1, channels, rate);
        }
        (low, high)
    }

    fn reset(&mut self) {
        for filter in &mut self.low {
            filter.reset();
        }
        for filter in &mut self.high {
            filter.reset();
        }
    }
}

#[cfg(test)]
#[path = "../tests/dsp/multiband.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/dsp/multiband_lookahead.rs"]
mod lookahead_tests;
