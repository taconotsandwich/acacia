//! Linked dynamics processors with fixed state and allocation-free callbacks.

use super::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectProcessor, AudioProcessorSnapshotError, MAX_CHANNELS,
    clamp_param, db_to_gain, defaults, flush_non_finite, frames_for_ms, gain_to_db, input_samples,
    smoothing_coefficient, snapshot,
};
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory};

mod state;

const MAX_LOOKAHEAD_MS: f32 = 5.0;

fn frame_peak(frame: &[f32]) -> f32 {
    frame.iter().fold(0.0, |peak, sample| peak.max(sample.abs()))
}

pub struct Compressor {
    values: [f32; 5],
    sample_rate: u32,
    envelope: f32,
    attack_coefficient: f32,
    release_coefficient: f32,
}

impl Compressor {
    pub const THRESHOLD_DB: usize = 0;
    pub const RATIO: usize = 1;
    pub const ATTACK_MS: usize = 2;
    pub const RELEASE_MS: usize = 3;
    pub const MAKEUP_DB: usize = 4;
    pub const PARAMS: &'static [AudioEffectParameterInfo] = &[
        AudioEffectParameterInfo::new("threshold_db", -80.0, 0.0, -18.0),
        AudioEffectParameterInfo::new("ratio", 1.0, 20.0, 4.0),
        AudioEffectParameterInfo::new("attack_ms", 0.0, 200.0, 10.0),
        AudioEffectParameterInfo::new("release_ms", 0.0, 2000.0, 100.0),
        AudioEffectParameterInfo::new("makeup_db", -24.0, 24.0, 0.0),
    ];

    pub fn new(sample_rate: u32) -> Self {
        let mut compressor = Self {
            values: defaults(Self::PARAMS),
            sample_rate,
            envelope: 0.0,
            attack_coefficient: 0.0,
            release_coefficient: 0.0,
        };
        compressor.recompute();
        compressor
    }

    fn recompute(&mut self) {
        self.attack_coefficient = smoothing_coefficient(self.values[Self::ATTACK_MS], self.sample_rate);
        self.release_coefficient = smoothing_coefficient(self.values[Self::RELEASE_MS], self.sample_rate);
    }

    fn gain(&self) -> f32 {
        let level_db = gain_to_db(self.envelope);
        let threshold_db = self.values[Self::THRESHOLD_DB];
        let reduction_db = if level_db > threshold_db {
            let compressed_db = threshold_db + (level_db - threshold_db) / self.values[Self::RATIO];
            compressed_db - level_db
        } else {
            0.0
        };
        db_to_gain(reduction_db + self.values[Self::MAKEUP_DB])
    }
}

impl AudioEffectProcessor for Compressor {
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), self.snapshot_state())
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), self.snapshot_state(), output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        self.restore_state(input)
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

        for frame in samples.chunks_exact_mut(channels) {
            let level = frame_peak(frame);
            let coefficient = if level > self.envelope {
                self.attack_coefficient
            } else {
                self.release_coefficient
            };
            self.envelope = coefficient * self.envelope + (1.0 - coefficient) * level;
            let gain = self.gain();
            for sample in frame {
                *sample *= gain;
            }
        }
        flush_non_finite(samples);
    }

    fn reset(&mut self) {
        self.envelope = 0.0;
    }

    fn tail_samples(&self) -> usize {
        0
    }

    fn set_param(&mut self, index: usize, value: crate::effects::AudioEffectParameterValue<'_>) -> bool {
        let Some(value) = clamp_param(Self::PARAMS, index, value) else {
            return false;
        };
        self.values[index] = value;
        self.recompute();
        true
    }

    fn param(&self, index: usize) -> Option<crate::effects::AudioEffectParameterValue<'_>> {
        (self.values.get(index).copied()).map(Into::into)
    }

    fn params(&self) -> &'static [AudioEffectParameterInfo] {
        Self::PARAMS
    }

    fn name(&self) -> &'static str {
        crate::engine::effect_name(AudioEffectKind::Compressor)
    }

    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Compressor
    }
}

pub struct Limiter {
    values: [f32; 3],
    sample_rate: u32,
    channels: usize,
    capacity: usize,
    lines: DspBuffer<f32>,
    peaks: DspBuffer<f32>,
    write: usize,
    lookahead_frames: usize,
    release_coefficient: f32,
    gain: f32,
}

impl Limiter {
    pub const CEILING_DB: usize = 0;
    pub const LOOKAHEAD_MS: usize = 1;
    pub const RELEASE_MS: usize = 2;
    pub const PARAMS: &'static [AudioEffectParameterInfo] = &[
        AudioEffectParameterInfo::new("ceiling_db", -24.0, 0.0, -0.1),
        AudioEffectParameterInfo::new("lookahead_ms", 0.0, MAX_LOOKAHEAD_MS, MAX_LOOKAHEAD_MS),
        AudioEffectParameterInfo::new("release_ms", 0.0, 2000.0, 50.0),
    ];

    pub fn new(channels: usize, sample_rate: u32, memory: &AudioMemory) -> Result<Self, AudioError> {
        let channels = channels.clamp(1, MAX_CHANNELS);
        let invalid_capacity = || AudioError::InvalidParameter {
            name: "effect history",
            reason: "capacity exceeds the addressable range",
        };
        let capacity = frames_for_ms(MAX_LOOKAHEAD_MS, sample_rate)
            .max(1)
            .checked_add(1)
            .ok_or_else(invalid_capacity)?;
        let samples = channels.checked_mul(capacity).ok_or_else(invalid_capacity)?;
        let mut limiter = Self {
            values: defaults(Self::PARAMS),
            sample_rate,
            channels,
            capacity,
            lines: DspBuffer::filled(samples, 0.0, memory)?,
            peaks: DspBuffer::filled(capacity, 0.0, memory)?,
            write: 0,
            lookahead_frames: 0,
            release_coefficient: 0.0,
            gain: 1.0,
        };
        limiter.recompute();
        Ok(limiter)
    }

    fn recompute(&mut self) {
        self.lookahead_frames = frames_for_ms(self.values[Self::LOOKAHEAD_MS], self.sample_rate).min(self.capacity - 1);
        self.release_coefficient = smoothing_coefficient(self.values[Self::RELEASE_MS], self.sample_rate);
    }

    fn lookahead_peak(&self, read: usize) -> f32 {
        let mut peak: f32 = 0.0;
        for offset in 0..=self.lookahead_frames {
            peak = peak.max(self.peaks[(read + offset) % self.capacity]);
        }
        peak
    }
}

impl AudioEffectProcessor for Limiter {
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), self.snapshot_state())
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), self.snapshot_state(), output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        self.restore_state(input)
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

        let active_channels = channels.min(self.channels);
        let capacity = self.capacity;
        let ceiling = db_to_gain(self.values[Self::CEILING_DB]);
        for frame in samples.chunks_exact_mut(channels) {
            let write = self.write;
            for (line, sample) in self
                .lines
                .chunks_exact_mut(capacity)
                .zip(frame.iter())
                .take(active_channels)
            {
                line[write] = *sample;
            }
            self.peaks[write] = frame_peak(&frame[..active_channels]);

            let read = (write + capacity - self.lookahead_frames) % capacity;
            let peak = self.lookahead_peak(read);
            let target_gain = if peak > ceiling { ceiling / peak } else { 1.0 };
            if target_gain < self.gain {
                self.gain = target_gain;
            } else {
                self.gain = self.release_coefficient * self.gain + (1.0 - self.release_coefficient) * target_gain;
            }

            for (line, sample) in self
                .lines
                .chunks_exact(capacity)
                .zip(frame.iter_mut())
                .take(active_channels)
            {
                *sample = (line[read] * self.gain).clamp(-ceiling, ceiling);
            }
            self.write = (write + 1) % capacity;
        }
        flush_non_finite(samples);
    }

    fn reset(&mut self) {
        self.lines.fill(0.0);
        self.peaks.fill(0.0);
        self.write = 0;
        self.gain = 1.0;
    }

    fn latency_frames(&self) -> usize {
        self.lookahead_frames
    }

    fn tail_samples(&self) -> usize {
        self.tail_samples_with_params(&[])
    }

    fn tail_samples_with_params(&self, ranges: &[super::AudioEffectParameterRange]) -> usize {
        let lookahead = super::tail::bounds(
            Self::PARAMS,
            ranges,
            Self::LOOKAHEAD_MS,
            self.values[Self::LOOKAHEAD_MS],
        )
        .1;
        frames_for_ms(lookahead, self.sample_rate).min(self.capacity - 1)
    }

    fn set_param(&mut self, index: usize, value: crate::effects::AudioEffectParameterValue<'_>) -> bool {
        let Some(value) = clamp_param(Self::PARAMS, index, value) else {
            return false;
        };
        self.values[index] = value;
        self.recompute();
        true
    }

    fn param(&self, index: usize) -> Option<crate::effects::AudioEffectParameterValue<'_>> {
        (self.values.get(index).copied()).map(Into::into)
    }

    fn params(&self) -> &'static [AudioEffectParameterInfo] {
        Self::PARAMS
    }

    fn name(&self) -> &'static str {
        crate::engine::effect_name(AudioEffectKind::Limiter)
    }

    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Limiter
    }
}

pub struct Gate {
    values: [f32; 4],
    sample_rate: u32,
    gain: f32,
    attack_coefficient: f32,
    release_coefficient: f32,
    hold_frames: usize,
    hold_remaining: usize,
}

impl Gate {
    pub const THRESHOLD_DB: usize = 0;
    pub const ATTACK_MS: usize = 1;
    pub const RELEASE_MS: usize = 2;
    pub const HOLD_MS: usize = 3;
    pub const PARAMS: &'static [AudioEffectParameterInfo] = &[
        AudioEffectParameterInfo::new("threshold_db", -80.0, 0.0, -40.0),
        AudioEffectParameterInfo::new("attack_ms", 0.0, 200.0, 1.0),
        AudioEffectParameterInfo::new("release_ms", 0.0, 2000.0, 100.0),
        AudioEffectParameterInfo::new("hold_ms", 0.0, 2000.0, 20.0),
    ];

    pub fn new(sample_rate: u32) -> Self {
        let mut gate = Self {
            values: defaults(Self::PARAMS),
            sample_rate,
            gain: 0.0,
            attack_coefficient: 0.0,
            release_coefficient: 0.0,
            hold_frames: 0,
            hold_remaining: 0,
        };
        gate.recompute();
        gate
    }

    fn recompute(&mut self) {
        self.attack_coefficient = smoothing_coefficient(self.values[Self::ATTACK_MS], self.sample_rate);
        self.release_coefficient = smoothing_coefficient(self.values[Self::RELEASE_MS], self.sample_rate);
        self.hold_frames = frames_for_ms(self.values[Self::HOLD_MS], self.sample_rate);
        self.hold_remaining = self.hold_remaining.min(self.hold_frames);
    }
}

impl AudioEffectProcessor for Gate {
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), self.snapshot_state())
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), self.snapshot_state(), output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        self.restore_state(input)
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

        let threshold = db_to_gain(self.values[Self::THRESHOLD_DB]);
        for frame in samples.chunks_exact_mut(channels) {
            if frame_peak(frame) >= threshold {
                self.hold_remaining = self.hold_frames;
                self.gain = self.attack_coefficient * self.gain + (1.0 - self.attack_coefficient);
            } else if self.hold_remaining > 0 {
                self.hold_remaining -= 1;
            } else {
                self.gain *= self.release_coefficient;
                if self.gain < 1e-5 {
                    self.gain = 0.0;
                }
            }
            for sample in frame {
                *sample *= self.gain;
            }
        }
        flush_non_finite(samples);
    }

    fn reset(&mut self) {
        self.gain = 0.0;
        self.hold_remaining = 0;
    }

    fn tail_samples(&self) -> usize {
        0
    }

    fn set_param(&mut self, index: usize, value: crate::effects::AudioEffectParameterValue<'_>) -> bool {
        let Some(value) = clamp_param(Self::PARAMS, index, value) else {
            return false;
        };
        self.values[index] = value;
        self.recompute();
        true
    }

    fn param(&self, index: usize) -> Option<crate::effects::AudioEffectParameterValue<'_>> {
        (self.values.get(index).copied()).map(Into::into)
    }

    fn params(&self) -> &'static [AudioEffectParameterInfo] {
        Self::PARAMS
    }

    fn name(&self) -> &'static str {
        crate::engine::effect_name(AudioEffectKind::Gate)
    }

    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Gate
    }
}

#[cfg(test)]
#[path = "../tests/effects/dynamics/mod.rs"]
mod tests;
