use std::f32::consts::TAU;
use std::marker::PhantomData;

use super::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectProcessor, AudioProcessorSnapshotError, MAX_CHANNELS,
    clamp_param, defaults, flush_non_finite, input_samples, snapshot,
};
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory};

pub type Chorus = ModulatedDelay<ChorusMode>;
pub type Flanger = ModulatedDelay<FlangerMode>;

pub trait DelayMode: Send + 'static {
    const KIND: AudioEffectKind;
    const PARAMS: &'static [AudioEffectParameterInfo];
}

pub struct ChorusMode;
pub struct FlangerMode;

impl DelayMode for ChorusMode {
    const KIND: AudioEffectKind = AudioEffectKind::Chorus;
    const PARAMS: &'static [AudioEffectParameterInfo] = &[
        AudioEffectParameterInfo::new("rate_hz", 0.01, 10.0, 0.8),
        AudioEffectParameterInfo::new("depth_ms", 0.0, 20.0, 5.0),
        AudioEffectParameterInfo::new("delay_ms", 1.0, 80.0, 20.0),
        AudioEffectParameterInfo::new("feedback", -0.95, 0.95, 0.0),
        AudioEffectParameterInfo::new("mix", 0.0, 1.0, 0.5),
    ];
}

impl DelayMode for FlangerMode {
    const KIND: AudioEffectKind = AudioEffectKind::Flanger;
    const PARAMS: &'static [AudioEffectParameterInfo] = &[
        AudioEffectParameterInfo::new("rate_hz", 0.01, 10.0, 0.3),
        AudioEffectParameterInfo::new("depth_ms", 0.0, 10.0, 2.0),
        AudioEffectParameterInfo::new("delay_ms", 0.1, 20.0, 2.5),
        AudioEffectParameterInfo::new("feedback", -0.95, 0.95, 0.5),
        AudioEffectParameterInfo::new("mix", 0.0, 1.0, 0.5),
    ];
}

pub struct ModulatedDelay<M: DelayMode> {
    values: [f32; 5],
    lines: DspBuffer<f32>,
    capacity: usize,
    write: usize,
    phase: f32,
    sample_rate: u32,
    mode: PhantomData<M>,
}

impl<M: DelayMode> ModulatedDelay<M> {
    fn snapshot(&self) -> impl serde::Serialize + '_ {
        (
            self.values,
            &*self.lines,
            self.capacity,
            self.write,
            self.phase,
            self.sample_rate,
        )
    }

    pub const RATE_HZ: usize = 0;
    pub const DEPTH_MS: usize = 1;
    pub const DELAY_MS: usize = 2;
    pub const FEEDBACK: usize = 3;
    pub const MIX: usize = 4;
    pub const PARAMS: &'static [AudioEffectParameterInfo] = M::PARAMS;

    pub fn new(channels: usize, sample_rate: u32, memory: &AudioMemory) -> Result<Self, AudioError> {
        let invalid_capacity = || AudioError::InvalidParameter {
            name: "effect history",
            reason: "capacity exceeds the addressable range",
        };
        let capacity = ((sample_rate.max(1) as f32 * 0.12).ceil() as usize)
            .checked_add(2)
            .ok_or_else(invalid_capacity)?;
        let samples = channels
            .clamp(1, MAX_CHANNELS)
            .checked_mul(capacity)
            .ok_or_else(invalid_capacity)?;
        Ok(Self {
            values: defaults(M::PARAMS),
            lines: DspBuffer::filled(samples, 0.0, memory)?,
            capacity,
            write: 0,
            phase: 0.0,
            sample_rate: sample_rate.max(1),
            mode: PhantomData,
        })
    }
}

impl<M: DelayMode> AudioEffectProcessor for ModulatedDelay<M> {
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), self.snapshot())
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), self.snapshot(), output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        let mut reader = snapshot::Reader::new(self.kind(), input)?;
        let values: [f32; 5] = reader.read()?;
        let lines = reader.samples(self.lines.len())?;
        let capacity = reader.read()?;
        let write = reader.read()?;
        let phase = reader.read()?;
        let sample_rate = reader.read()?;
        reader.finish()?;
        if !snapshot::parameters(&values, M::PARAMS)
            || capacity != self.capacity
            || write >= capacity
            || !(0.0..1.0).contains(&phase)
            || sample_rate == 0
        {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.values = values;
        lines.copy_to(&mut self.lines);
        self.write = write;
        self.phase = phase;
        self.sample_rate = sample_rate;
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
        self.sample_rate = sample_rate.max(1);
        let rate = self.sample_rate as f32;
        for frame in samples.chunks_exact_mut(channels) {
            for (channel, (line, sample)) in self
                .lines
                .chunks_exact_mut(self.capacity)
                .zip(frame.iter_mut())
                .enumerate()
            {
                let lfo = (TAU * (self.phase + channel as f32 * 0.25)).sin();
                let delay = ((self.values[Self::DELAY_MS] + lfo * self.values[Self::DEPTH_MS]) * rate * 0.001)
                    .clamp(1.0, (self.capacity - 2) as f32);
                let position = (self.write as f64 - f64::from(delay)).rem_euclid(self.capacity as f64);
                let index = position.floor() as usize % self.capacity;
                let fraction = position.fract() as f32;
                let wet = line[index] + (line[(index + 1) % self.capacity] - line[index]) * fraction;
                let next = *sample + wet * self.values[Self::FEEDBACK];
                line[self.write] = if next.is_finite() { next } else { 0.0 };
                *sample += (wet - *sample) * self.values[Self::MIX];
            }
            self.write = (self.write + 1) % self.capacity;
            self.phase = (self.phase + self.values[Self::RATE_HZ] / rate).fract();
        }
        flush_non_finite(samples);
    }

    fn reset(&mut self) {
        self.lines.fill(0.0);
        self.write = 0;
        self.phase = 0.0;
    }
    fn tail_samples(&self) -> usize {
        self.tail_samples_with_params(&[])
    }
    fn tail_samples_with_params(&self, ranges: &[super::AudioEffectParameterRange]) -> usize {
        let range = |index| super::tail::bounds(M::PARAMS, ranges, index, self.values[index]);
        if range(Self::MIX).1 == 0.0 {
            return 0;
        }
        let (low, high) = range(Self::FEEDBACK);
        self.capacity
            .saturating_mul(super::tail::decay_repeats(low.abs().max(high.abs())))
    }
    fn set_param(&mut self, index: usize, value: crate::effects::AudioEffectParameterValue<'_>) -> bool {
        let Some(value) = clamp_param(M::PARAMS, index, value) else {
            return false;
        };
        self.values[index] = value;
        true
    }
    fn param(&self, index: usize) -> Option<crate::effects::AudioEffectParameterValue<'_>> {
        (self.values.get(index).copied()).map(Into::into)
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
