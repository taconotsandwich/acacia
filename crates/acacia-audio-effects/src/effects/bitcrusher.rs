use super::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectProcessor, AudioProcessorSnapshotError, MAX_CHANNELS,
    clamp_param, defaults, input_samples, snapshot,
};

pub struct Bitcrusher {
    values: [f32; 3],
    held: [f32; MAX_CHANNELS],
    countdown: usize,
}

impl Bitcrusher {
    pub const BITS: usize = 0;
    pub const DOWNSAMPLE: usize = 1;
    pub const MIX: usize = 2;
    pub const PARAMS: &'static [AudioEffectParameterInfo] = &[
        AudioEffectParameterInfo::new("bits", 1.0, 24.0, 8.0),
        AudioEffectParameterInfo::new("downsample", 1.0, 64.0, 1.0),
        AudioEffectParameterInfo::new("mix", 0.0, 1.0, 1.0),
    ];
    pub fn new() -> Self {
        Self {
            values: defaults(Self::PARAMS),
            held: [0.0; MAX_CHANNELS],
            countdown: 0,
        }
    }
}

impl Default for Bitcrusher {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEffectProcessor for Bitcrusher {
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), (self.values, self.held.as_slice(), self.countdown))
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), (self.values, self.held.as_slice(), self.countdown), output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        let (values, held, countdown): ([f32; 3], Vec<f32>, usize) = snapshot::read(self.kind(), input)?;
        let held: [f32; MAX_CHANNELS] = held.try_into().map_err(|_| AudioProcessorSnapshotError::InvalidState)?;
        if !snapshot::parameters(&values, Self::PARAMS)
            || countdown >= 64
            || !held.iter().all(|value| (-1.0..=1.0).contains(value))
        {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.values = values;
        self.held = held;
        self.countdown = countdown;
        Ok(())
    }

    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        _sample_rate: u32,
        _sidechain: Option<crate::effects::AudioEffectSidechain<'_>>,
    ) {
        let Some(samples) = input_samples(buffer, frames, channels) else {
            return;
        };
        let levels = (1u32 << (self.values[Self::BITS].round() as u32 - 1)) as f32;
        for frame in samples.chunks_exact_mut(channels) {
            for (sample, held) in frame.iter_mut().zip(&mut self.held) {
                if self.countdown == 0 {
                    *held = ((*sample).clamp(-1.0, 1.0) * levels)
                        .round()
                        .clamp(-levels, levels - 1.0)
                        / levels;
                }
                *sample = *sample * (1.0 - self.values[Self::MIX]) + *held * self.values[Self::MIX];
            }
            if self.countdown == 0 {
                self.countdown = self.values[Self::DOWNSAMPLE].round() as usize;
            }
            self.countdown -= 1;
        }
    }
    fn reset(&mut self) {
        self.held.fill(0.0);
        self.countdown = 0;
    }
    fn tail_samples(&self) -> usize {
        self.tail_samples_with_params(&[])
    }
    fn tail_samples_with_params(&self, ranges: &[super::AudioEffectParameterRange]) -> usize {
        super::tail::bounds(Self::PARAMS, ranges, Self::DOWNSAMPLE, self.values[Self::DOWNSAMPLE])
            .1
            .round() as usize
    }
    fn set_param(&mut self, index: usize, value: crate::effects::AudioEffectParameterValue<'_>) -> bool {
        let Some(value) = clamp_param(Self::PARAMS, index, value) else {
            return false;
        };
        self.values[index] = value;
        true
    }
    fn param(&self, index: usize) -> Option<crate::effects::AudioEffectParameterValue<'_>> {
        (self.values.get(index).copied()).map(Into::into)
    }
    fn params(&self) -> &'static [AudioEffectParameterInfo] {
        Self::PARAMS
    }
    fn name(&self) -> &'static str {
        crate::engine::effect_name(AudioEffectKind::Bitcrusher)
    }
    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Bitcrusher
    }
}
