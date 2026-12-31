//! An eight-line feedback delay network with damped, orthonormal feedback.

use super::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectProcessor, AudioProcessorSnapshotError, MAX_CHANNELS,
    clamp_param, defaults, flush_non_finite, frames_for_ms, input_samples, snapshot,
};
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory};

mod state;

const LINE_COUNT: usize = 8;
const MAX_PRE_DELAY_MS: f32 = 100.0;
const REFERENCE_SAMPLE_RATE: f32 = 48_000.0;
const MIN_ROOM_SCALE: f32 = 0.25;
const INV_SQRT_8: f32 = 0.353_553_38;
const BASE_LINE_FRAMES: [usize; LINE_COUNT] = [967, 1213, 1559, 1999, 2477, 3011, 3533, 4217];

pub struct Reverb {
    values: [f32; 5],
    sample_rate: u32,
    channels: usize,
    channel_gains: [f32; MAX_CHANNELS],
    line_capacity: usize,
    lines: DspBuffer<f32>,
    line_lengths: [usize; LINE_COUNT],
    line_write: usize,
    damping_state: DspBuffer<f32>,
    damping_coefficient: f32,
    feedback_gains: [f32; LINE_COUNT],
    pre_delay_capacity: usize,
    pre_delay: DspBuffer<f32>,
    pre_delay_frames: usize,
    pre_delay_position: usize,
}

impl Reverb {
    pub const ROOM_SIZE: usize = 0;
    pub const DAMPING: usize = 1;
    pub const PRE_DELAY_MS: usize = 2;
    pub const MIX: usize = 3;
    pub const DECAY_SECONDS: usize = 4;
    pub const PARAMS: &'static [AudioEffectParameterInfo] = &[
        AudioEffectParameterInfo::new("room_size", 0.0, 1.0, 0.7),
        AudioEffectParameterInfo::new("damping", 0.0, 1.0, 0.35),
        AudioEffectParameterInfo::new("pre_delay_ms", 0.0, MAX_PRE_DELAY_MS, 20.0),
        AudioEffectParameterInfo::new("mix", 0.0, 1.0, 0.35),
        AudioEffectParameterInfo::new("decay_seconds", 0.1, 20.0, 1.5),
    ];

    pub fn new(channels: usize, sample_rate: u32, memory: &AudioMemory) -> Result<Self, AudioError> {
        let channels = channels.clamp(1, MAX_CHANNELS);
        let invalid_capacity = || AudioError::InvalidParameter {
            name: "effect history",
            reason: "capacity exceeds the addressable range",
        };
        let rate_scale = sample_rate.max(1) as f32 / REFERENCE_SAMPLE_RATE;
        let line_capacity = ((BASE_LINE_FRAMES[LINE_COUNT - 1] as f32 * rate_scale).ceil() as usize)
            .checked_add(2)
            .ok_or_else(invalid_capacity)?;
        let pre_delay_capacity = frames_for_ms(MAX_PRE_DELAY_MS, sample_rate)
            .max(1)
            .checked_add(1)
            .ok_or_else(invalid_capacity)?;
        let line_samples = LINE_COUNT.checked_mul(line_capacity).ok_or_else(invalid_capacity)?;
        let pre_delay_samples = LINE_COUNT
            .checked_mul(pre_delay_capacity)
            .ok_or_else(invalid_capacity)?;
        let mut reverb = Self {
            values: defaults(Self::PARAMS),
            sample_rate,
            channels,
            channel_gains: std::array::from_fn(|channel| {
                if channel < channels {
                    1.0 / ((channels - channel % LINE_COUNT).div_ceil(LINE_COUNT) as f32).sqrt()
                } else {
                    0.0
                }
            }),
            line_capacity,
            lines: DspBuffer::filled(line_samples, 0.0, memory)?,
            line_lengths: [1; LINE_COUNT],
            line_write: 0,
            damping_state: DspBuffer::filled(LINE_COUNT, 0.0, memory)?,
            damping_coefficient: 0.0,
            feedback_gains: [0.0; LINE_COUNT],
            pre_delay_capacity,
            pre_delay: DspBuffer::filled(pre_delay_samples, 0.0, memory)?,
            pre_delay_frames: 0,
            pre_delay_position: 0,
        };
        reverb.recompute();
        Ok(reverb)
    }

    fn recompute(&mut self) {
        let rate = self.sample_rate.max(1) as f32;
        let room_scale = MIN_ROOM_SCALE + self.values[Self::ROOM_SIZE] * (1.0 - MIN_ROOM_SCALE);
        let decay_seconds = self.values[Self::DECAY_SECONDS];
        for (index, base_frames) in BASE_LINE_FRAMES.iter().copied().enumerate() {
            let length = line_length(base_frames, room_scale, rate, self.line_capacity);
            self.line_lengths[index] = length;
            let delay_seconds = length as f32 / rate;
            self.feedback_gains[index] = 10.0f32.powf(-3.0 * delay_seconds / decay_seconds);
        }
        self.damping_coefficient = self.values[Self::DAMPING] * 0.8;
        self.pre_delay_frames =
            frames_for_ms(self.values[Self::PRE_DELAY_MS], self.sample_rate).min(self.pre_delay_capacity - 1);
    }

    fn pre_delayed_inputs(&mut self, input: [f32; LINE_COUNT]) -> [f32; LINE_COUNT] {
        let read =
            (self.pre_delay_position + self.pre_delay_capacity - self.pre_delay_frames) % self.pre_delay_capacity;
        let mut output = input;
        for (line, (output, input)) in output.iter_mut().zip(input).enumerate() {
            let base = line * self.pre_delay_capacity;
            self.pre_delay[base + self.pre_delay_position] = input;
            if self.pre_delay_frames != 0 {
                *output = self.pre_delay[base + read];
            }
        }
        output
    }

    fn process_network(&mut self, input: [f32; LINE_COUNT]) -> [f32; LINE_COUNT] {
        let mut delayed = [0.0; LINE_COUNT];
        let mut feedback_input = [0.0; LINE_COUNT];
        for (line, (delayed, feedback_input)) in delayed.iter_mut().zip(feedback_input.iter_mut()).enumerate() {
            let offset = line * self.line_capacity;
            let read = (self.line_write + self.line_capacity - self.line_lengths[line]) % self.line_capacity;
            let value = self.lines[offset + read];
            let damped = value * (1.0 - self.damping_coefficient) + self.damping_state[line] * self.damping_coefficient;
            let damped = if damped.is_finite() { damped } else { 0.0 };
            self.damping_state[line] = damped;
            *delayed = damped;
            *feedback_input = damped * self.feedback_gains[line];
        }

        let feedback = hadamard8(feedback_input);
        for (line, (feedback, input)) in feedback.into_iter().zip(input).enumerate() {
            let offset = line * self.line_capacity;
            let next = feedback + input;
            self.lines[offset + self.line_write] = if next.is_finite() { next } else { 0.0 };
        }
        hadamard8(delayed)
    }

    fn advance(&mut self) {
        self.line_write += 1;
        if self.line_write == self.line_capacity {
            self.line_write = 0;
        }
        self.pre_delay_position += 1;
        if self.pre_delay_position == self.pre_delay_capacity {
            self.pre_delay_position = 0;
        }
    }
}

impl AudioEffectProcessor for Reverb {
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
        let mix = self.values[Self::MIX];
        for frame in samples.chunks_exact_mut(channels) {
            let mut dry = [0.0; LINE_COUNT];
            // Unit-length rows fold channels into the fixed delay network;
            // the transpose distributes its wet field without growing gain.
            for (channel, sample) in frame[..active_channels].iter().enumerate() {
                let sample = if sample.is_finite() { *sample } else { 0.0 };
                dry[channel % LINE_COUNT] += sample * self.channel_gains[channel];
            }
            let encoded = hadamard8(dry);
            let input = self.pre_delayed_inputs(encoded);
            let wet = self.process_network(input);
            for (channel, sample) in frame[..active_channels].iter_mut().enumerate() {
                *sample = *sample * (1.0 - mix) + wet[channel % LINE_COUNT] * self.channel_gains[channel] * mix;
            }
            self.advance();
        }
        flush_non_finite(samples);
    }

    fn reset(&mut self) {
        self.lines.fill(0.0);
        self.line_write = 0;
        self.damping_state.fill(0.0);
        self.pre_delay.fill(0.0);
        self.pre_delay_position = 0;
    }

    fn tail_samples(&self) -> usize {
        self.tail_samples_with_params(&[])
    }
    fn tail_samples_with_params(&self, ranges: &[super::AudioEffectParameterRange]) -> usize {
        let upper = |index| super::tail::bounds(Self::PARAMS, ranges, index, self.values[index]).1;
        if upper(Self::MIX) <= 0.0 {
            return 0;
        }
        let damping = upper(Self::DAMPING) * 0.8;
        let damping_tail = if damping <= 0.0 {
            0
        } else {
            (0.001f32.ln() / damping.ln()).ceil() as usize
        };
        let room_scale = MIN_ROOM_SCALE + upper(Self::ROOM_SIZE) * (1.0 - MIN_ROOM_SCALE);
        let line = line_length(
            BASE_LINE_FRAMES[LINE_COUNT - 1],
            room_scale,
            self.sample_rate.max(1) as f32,
            self.line_capacity,
        );
        frames_for_ms(upper(Self::PRE_DELAY_MS), self.sample_rate).min(self.pre_delay_capacity - 1)
            + line
            + (upper(Self::DECAY_SECONDS) * self.sample_rate as f32).ceil() as usize
            + damping_tail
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
        crate::engine::effect_name(AudioEffectKind::Reverb)
    }

    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Reverb
    }
}

fn hadamard8(input: [f32; LINE_COUNT]) -> [f32; LINE_COUNT] {
    let a0 = input[0] + input[1];
    let a1 = input[0] - input[1];
    let a2 = input[2] + input[3];
    let a3 = input[2] - input[3];
    let a4 = input[4] + input[5];
    let a5 = input[4] - input[5];
    let a6 = input[6] + input[7];
    let a7 = input[6] - input[7];
    let b0 = a0 + a2;
    let b1 = a1 + a3;
    let b2 = a0 - a2;
    let b3 = a1 - a3;
    let b4 = a4 + a6;
    let b5 = a5 + a7;
    let b6 = a4 - a6;
    let b7 = a5 - a7;
    [
        (b0 + b4) * INV_SQRT_8,
        (b1 + b5) * INV_SQRT_8,
        (b2 + b6) * INV_SQRT_8,
        (b3 + b7) * INV_SQRT_8,
        (b0 - b4) * INV_SQRT_8,
        (b1 - b5) * INV_SQRT_8,
        (b2 - b6) * INV_SQRT_8,
        (b3 - b7) * INV_SQRT_8,
    ]
}

#[cfg(test)]
#[path = "../tests/effects/reverb/mod.rs"]
mod tests;

fn line_length(base: usize, room_scale: f32, rate: f32, capacity: usize) -> usize {
    let scaled = base as f32 * (rate / REFERENCE_SAMPLE_RATE) * room_scale;
    let mut length = (scaled.round() as usize).max(1);
    if length.is_multiple_of(2) {
        length += 1;
    }
    length.min(capacity - 1)
}
