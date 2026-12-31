use super::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectProcessor, AudioProcessorSnapshotError, clamp_param,
    db_to_gain, defaults, flush_non_finite, input_samples, snapshot,
};

pub struct Distortion {
    values: [f32; 3],
}

impl Distortion {
    pub const DRIVE_DB: usize = 0;
    pub const MIX: usize = 1;
    pub const OUTPUT_DB: usize = 2;
    pub const PARAMS: &'static [AudioEffectParameterInfo] = &[
        AudioEffectParameterInfo::new("drive_db", 0.0, 36.0, 12.0),
        AudioEffectParameterInfo::new("mix", 0.0, 1.0, 1.0),
        AudioEffectParameterInfo::new("output_db", -80.0, 12.0, -6.0),
    ];
    pub fn new() -> Self {
        Self {
            values: defaults(Self::PARAMS),
        }
    }
}

impl Default for Distortion {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEffectProcessor for Distortion {
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), self.values)
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), self.values, output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        let values: [f32; 3] = snapshot::read(self.kind(), input)?;
        if !snapshot::parameters(&values, Self::PARAMS) {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.values = values;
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
        let drive = db_to_gain(self.values[Self::DRIVE_DB]);
        let normalize = drive.tanh();
        let output = db_to_gain(self.values[Self::OUTPUT_DB]);
        for sample in samples.iter_mut() {
            let wet = (*sample * drive).tanh() / normalize;
            *sample = (*sample * (1.0 - self.values[Self::MIX]) + wet * self.values[Self::MIX]) * output;
        }
        flush_non_finite(samples);
    }
    fn reset(&mut self) {}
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
        crate::engine::effect_name(AudioEffectKind::Distortion)
    }
    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Distortion
    }
}
