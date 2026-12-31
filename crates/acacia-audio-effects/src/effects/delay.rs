//! A feedback delay on rings preallocated for two seconds per channel.

use super::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectProcessor, AudioProcessorSnapshotError, MAX_CHANNELS,
    clamp_param, defaults, flush_non_finite, frames_for_ms, input_samples, snapshot,
};
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory};

pub const MAX_DELAY_MS: f32 = 2000.0;

pub struct Delay {
    values: [f32; 3],
    sample_rate: u32,
    /// Frames per channel ring.
    capacity: usize,
    /// `channels` rings of `capacity` frames, back to back.
    lines: DspBuffer<f32>,
    write: usize,
    delay_frames: usize,
}

impl Delay {
    fn snapshot(&self) -> impl serde::Serialize + '_ {
        (
            self.values,
            self.sample_rate,
            self.capacity,
            &*self.lines,
            self.write,
            self.delay_frames,
        )
    }

    pub const TIME_MS: usize = 0;
    pub const FEEDBACK: usize = 1;
    pub const MIX: usize = 2;
    pub const PARAMS: &'static [AudioEffectParameterInfo] = &[
        AudioEffectParameterInfo::new("time_ms", 0.0, MAX_DELAY_MS, 250.0),
        // Below unity so the repeats stay bounded whatever comes in.
        AudioEffectParameterInfo::new("feedback", 0.0, 0.95, 0.4),
        AudioEffectParameterInfo::new("mix", 0.0, 1.0, 0.5),
    ];

    pub fn new(channels: usize, sample_rate: u32, memory: &AudioMemory) -> Result<Self, AudioError> {
        let channels = channels.clamp(1, MAX_CHANNELS);
        let invalid_capacity = || AudioError::InvalidParameter {
            name: "delay history",
            reason: "capacity exceeds the addressable range",
        };
        let capacity = frames_for_ms(MAX_DELAY_MS, sample_rate)
            .max(1)
            .checked_add(1)
            .ok_or_else(invalid_capacity)?;
        let samples = channels.checked_mul(capacity).ok_or_else(invalid_capacity)?;
        let mut delay = Self {
            values: defaults(Self::PARAMS),
            sample_rate,
            capacity,
            lines: DspBuffer::filled(samples, 0.0, memory)?,
            write: 0,
            delay_frames: 1,
        };
        delay.recompute();
        Ok(delay)
    }

    /// A rate above the construction rate clamps to the preallocated ring.
    fn recompute(&mut self) {
        self.delay_frames = frames_for_ms(self.values[Self::TIME_MS], self.sample_rate).min(self.capacity - 1);
    }
}

impl AudioEffectProcessor for Delay {
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), self.snapshot())
    }

    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), self.snapshot(), output)
    }

    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        let mut reader = snapshot::Reader::new(self.kind(), input)?;
        let values: [f32; 3] = reader.read()?;
        let sample_rate = reader.read()?;
        let capacity = reader.read()?;
        let lines = reader.samples(self.lines.len())?;
        let write = reader.read()?;
        let delay_frames = reader.read()?;
        reader.finish()?;
        if !snapshot::parameters(&values, Self::PARAMS)
            || capacity != self.capacity
            || write >= capacity
            || delay_frames >= capacity
            || delay_frames != frames_for_ms(values[Self::TIME_MS], sample_rate).min(capacity - 1)
        {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.values = values;
        self.sample_rate = sample_rate;
        lines.copy_to(&mut self.lines);
        self.write = write;
        self.delay_frames = delay_frames;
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
        let feedback = self.values[Self::FEEDBACK];
        let mix = self.values[Self::MIX];
        let capacity = self.capacity;
        if self.delay_frames == 0 {
            return;
        }
        for frame in samples.chunks_exact_mut(channels) {
            let read = (self.write + capacity - self.delay_frames) % capacity;
            let write = self.write;
            for (line, sample) in self.lines.chunks_exact_mut(capacity).zip(frame.iter_mut()) {
                let delayed = line[read];
                let next = *sample + delayed * feedback;
                line[write] = if next.is_finite() { next } else { 0.0 };
                *sample = *sample * (1.0 - mix) + delayed * mix;
            }
            self.write = (write + 1) % capacity;
        }
        flush_non_finite(samples);
    }

    fn reset(&mut self) {
        self.lines.fill(0.0);
        self.write = 0;
    }

    /// Frames until the repeats fall 60 dB below the first echo.
    fn tail_samples(&self) -> usize {
        self.tail_samples_with_params(&[])
    }

    fn tail_samples_with_params(&self, ranges: &[super::AudioEffectParameterRange]) -> usize {
        let upper = |index| super::tail::bounds(Self::PARAMS, ranges, index, self.values[index]).1;
        if upper(Self::MIX) <= 0.0 {
            return 0;
        }
        let frames = frames_for_ms(upper(Self::TIME_MS), self.sample_rate).min(self.capacity - 1);
        frames.saturating_mul(super::tail::decay_repeats(upper(Self::FEEDBACK)))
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
        crate::engine::effect_name(AudioEffectKind::Delay)
    }

    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Delay
    }
}

#[cfg(test)]
#[path = "../tests/effects/delay/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/effects/delay/memory.rs"]
mod memory_tests;
