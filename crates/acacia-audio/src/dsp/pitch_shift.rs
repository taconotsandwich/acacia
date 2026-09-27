use super::{
    DspEffect, DspEffectKind, DspParam, MAX_CHANNELS, clamp_param, defaults, flush_non_finite,
    input_samples,
};

const HOP: usize = 512;
const WINDOW: usize = HOP * 2;
const SEARCH: usize = 64;
const CAPACITY: usize = WINDOW * 8;
const PRIMING: usize = WINDOW + SEARCH + 2;

/// WSOLA time stretching followed by fractional resampling. Both stages run
/// from fixed rings, including lookahead for fractional resampling.
pub struct PitchShift {
    values: [f32; 2],
    channels: usize,
    input: Box<[f32]>,
    stretched: Box<[f32]>,
    overlap: Box<[f32]>,
    input_written: u64,
    output_written: u64,
    analysis_position: f64,
    read_position: f64,
    initialized: bool,
}

impl PitchShift {
    pub const SEMITONES: usize = 0;
    pub const MIX: usize = 1;
    pub const PARAMS: &'static [DspParam] = &[
        DspParam::new("semitones", -24.0, 24.0, 0.0),
        DspParam::new("mix", 0.0, 1.0, 1.0),
    ];

    pub fn new(channels: usize) -> Self {
        let channels = channels.clamp(1, MAX_CHANNELS);
        Self {
            values: defaults(Self::PARAMS),
            channels,
            input: vec![0.0; CAPACITY * channels].into_boxed_slice(),
            stretched: vec![0.0; CAPACITY * channels].into_boxed_slice(),
            overlap: vec![0.0; HOP * channels].into_boxed_slice(),
            input_written: 0,
            output_written: 0,
            analysis_position: 0.0,
            read_position: 0.0,
            initialized: false,
        }
    }

    pub const fn latency_frames(&self) -> usize {
        PRIMING - 1
    }

    fn input_sample(&self, frame: u64, channel: usize) -> f32 {
        self.input[frame as usize % CAPACITY * self.channels + channel]
    }

    fn best_overlap(&self, nominal: u64) -> u64 {
        if !self.initialized {
            return nominal;
        }
        let oldest = self.input_written.saturating_sub(CAPACITY as u64);
        let lower = nominal.saturating_sub(SEARCH as u64).max(oldest);
        let upper = (nominal + SEARCH as u64).min(self.input_written.saturating_sub(WINDOW as u64));
        let reference_energy: f64 = self
            .overlap
            .iter()
            .map(|sample| f64::from(*sample).powi(2))
            .sum();
        if reference_energy < 1e-12 {
            return nominal.clamp(lower, upper);
        }
        let mut best = nominal.clamp(lower, upper);
        let mut best_score = f64::NEG_INFINITY;
        for candidate in lower..=upper {
            let mut dot = 0.0;
            let mut energy = 0.0;
            for (index, previous) in self.overlap.iter().enumerate() {
                let sample = f64::from(self.input_sample(
                    candidate + (index / self.channels) as u64,
                    index % self.channels,
                ));
                dot += f64::from(*previous) * sample;
                energy += sample * sample;
            }
            let score = dot / (energy * reference_energy).max(1e-24).sqrt()
                - candidate.abs_diff(nominal) as f64 * 1e-8;
            if score > best_score {
                best = candidate;
                best_score = score;
            }
        }
        best
    }

    fn synthesize(&mut self, ratio: f64) -> bool {
        if !self.initialized && self.input_written < PRIMING as u64 {
            return false;
        }
        let nominal = self.analysis_position.round() as u64;
        if nominal.saturating_add((WINDOW + SEARCH) as u64) > self.input_written {
            return false;
        }
        let start = self.best_overlap(nominal);
        for frame in 0..HOP {
            let weight = frame as f32 / HOP as f32;
            for channel in 0..self.channels {
                let sample = self.input_sample(start + frame as u64, channel);
                let index = frame * self.channels + channel;
                let blended = if self.initialized {
                    self.overlap[index] * (1.0 - weight) + sample * weight
                } else {
                    sample
                };
                let output_index =
                    (self.output_written as usize + frame) % CAPACITY * self.channels + channel;
                self.stretched[output_index] = if blended.is_finite() { blended } else { 0.0 };
                self.overlap[index] = self.input_sample(start + (frame + HOP) as u64, channel);
            }
        }
        self.output_written += HOP as u64;
        self.analysis_position += HOP as f64 / ratio;
        self.initialized = true;
        true
    }
}

impl DspEffect for PitchShift {
    fn process(&mut self, buffer: &mut [f32], frames: usize, channels: usize, _sample_rate: u32) {
        let Some(samples) = input_samples(buffer, frames, channels) else {
            return;
        };
        let ratio = 2f64.powf(f64::from(self.values[Self::SEMITONES]) / 12.0);
        for frame in samples.chunks_exact_mut(channels) {
            for channel in 0..self.channels {
                self.input[self.input_written as usize % CAPACITY * self.channels + channel] =
                    frame.get(channel).copied().unwrap_or(0.0);
            }
            self.input_written += 1;
            let read = self.read_position.floor() as u64;
            let fraction = (self.read_position - read as f64) as f32;
            while self.output_written <= read + 1 {
                if !self.synthesize(ratio) {
                    break;
                }
            }
            let ready = self.output_written > read + 1;
            for (channel, sample) in frame.iter_mut().take(self.channels).enumerate() {
                let wet = if ready {
                    let left = self.stretched[read as usize % CAPACITY * self.channels + channel];
                    let right =
                        self.stretched[(read as usize + 1) % CAPACITY * self.channels + channel];
                    left + (right - left) * fraction
                } else {
                    0.0
                };
                let dry = if self.input_written >= PRIMING as u64 {
                    self.input_sample(self.input_written - PRIMING as u64, channel)
                } else {
                    0.0
                };
                *sample = dry * (1.0 - self.values[Self::MIX]) + wet * self.values[Self::MIX];
            }
            if ready {
                self.read_position += ratio;
            }
        }
        flush_non_finite(samples);
    }
    fn reset(&mut self) {
        self.input.fill(0.0);
        self.stretched.fill(0.0);
        self.overlap.fill(0.0);
        self.input_written = 0;
        self.output_written = 0;
        self.analysis_position = 0.0;
        self.read_position = 0.0;
        self.initialized = false;
    }
    fn latency_frames(&self) -> usize {
        PitchShift::latency_frames(self)
    }
    fn tail_samples(&self) -> usize {
        WINDOW * 2 + SEARCH
    }
    fn set_param(&mut self, index: usize, value: crate::dsp::DspValue<'_>) -> bool {
        let Some(value) = clamp_param(Self::PARAMS, index, value) else {
            return false;
        };
        self.values[index] = value;
        true
    }
    fn param(&self, index: usize) -> Option<crate::dsp::DspValue<'_>> {
        (self.values.get(index).copied()).map(Into::into)
    }
    fn params(&self) -> &'static [DspParam] {
        Self::PARAMS
    }
    fn name(&self) -> &'static str {
        DspEffectKind::PitchShift.name()
    }
    fn kind(&self) -> DspEffectKind {
        DspEffectKind::PitchShift
    }
}

#[cfg(test)]
#[path = "../tests/dsp/pitch_shift.rs"]
mod tests;
