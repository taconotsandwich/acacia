use super::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectProcessor, AudioProcessorSnapshotError, clamp_param,
    defaults, input_samples, snapshot,
};

pub struct Tremolo {
    values: [f32; 2],
    phase: f32,
}

impl Tremolo {
    pub const RATE_HZ: usize = 0;
    pub const DEPTH: usize = 1;
    pub const PARAMS: &'static [AudioEffectParameterInfo] = &[
        AudioEffectParameterInfo::new("rate_hz", 0.01, 20.0, 4.0),
        AudioEffectParameterInfo::new("depth", 0.0, 1.0, 0.5),
    ];
    pub fn new() -> Self {
        Self {
            values: defaults(Self::PARAMS),
            phase: 0.0,
        }
    }
}

impl Default for Tremolo {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEffectProcessor for Tremolo {
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), (self.values, self.phase))
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), (self.values, self.phase), output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        let (values, phase): ([f32; 2], f32) = snapshot::read(self.kind(), input)?;
        if !snapshot::parameters(&values, Self::PARAMS) || !(0.0..1.0).contains(&phase) {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.values = values;
        self.phase = phase;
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
        for frame in samples.chunks_exact_mut(channels) {
            let gain = 1.0 - self.values[Self::DEPTH] * (0.5 + 0.5 * (std::f32::consts::TAU * self.phase).sin());
            for sample in frame {
                *sample *= gain;
            }
            self.phase = (self.phase + self.values[Self::RATE_HZ] / sample_rate.max(1) as f32).fract();
        }
    }
    fn reset(&mut self) {
        self.phase = 0.0;
    }
    fn tail_samples(&self) -> usize {
        0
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
        crate::engine::effect_name(AudioEffectKind::Tremolo)
    }
    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Tremolo
    }
}
