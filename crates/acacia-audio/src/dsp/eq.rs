use super::{DspEffect, DspEffectKind, DspParam, DspSnapshotError, Peaking, clamp_param, snapshot};
use std::f32::consts::FRAC_1_SQRT_2;

pub struct Eq {
    bands: [Peaking; 4],
}

impl Eq {
    pub const PARAMS: &'static [DspParam] = &[
        DspParam::new("low_frequency", 10.0, 20_000.0, 100.0),
        DspParam::new("low_q", 0.1, 20.0, FRAC_1_SQRT_2),
        DspParam::new("low_gain_db", -24.0, 24.0, 0.0),
        DspParam::new("low_mid_frequency", 10.0, 20_000.0, 500.0),
        DspParam::new("low_mid_q", 0.1, 20.0, FRAC_1_SQRT_2),
        DspParam::new("low_mid_gain_db", -24.0, 24.0, 0.0),
        DspParam::new("high_mid_frequency", 10.0, 20_000.0, 2_500.0),
        DspParam::new("high_mid_q", 0.1, 20.0, FRAC_1_SQRT_2),
        DspParam::new("high_mid_gain_db", -24.0, 24.0, 0.0),
        DspParam::new("high_frequency", 10.0, 20_000.0, 10_000.0),
        DspParam::new("high_q", 0.1, 20.0, FRAC_1_SQRT_2),
        DspParam::new("high_gain_db", -24.0, 24.0, 0.0),
    ];
    pub const LOW_FREQUENCY: usize = 0;
    pub const LOW_Q: usize = 1;
    pub const LOW_GAIN_DB: usize = 2;
    pub const LOW_MID_FREQUENCY: usize = 3;
    pub const LOW_MID_Q: usize = 4;
    pub const LOW_MID_GAIN_DB: usize = 5;
    pub const HIGH_MID_FREQUENCY: usize = 6;
    pub const HIGH_MID_Q: usize = 7;
    pub const HIGH_MID_GAIN_DB: usize = 8;
    pub const HIGH_FREQUENCY: usize = 9;
    pub const HIGH_Q: usize = 10;
    pub const HIGH_GAIN_DB: usize = 11;

    pub fn new(sample_rate: u32) -> Self {
        let mut effect = Self {
            bands: std::array::from_fn(|_| Peaking::new(sample_rate)),
        };
        for (index, param) in Self::PARAMS.iter().enumerate() {
            effect.set_param(index, param.default_value());
        }
        effect
    }
}

impl DspEffect for Eq {
    fn snapshot_size(&self) -> Result<usize, DspSnapshotError> {
        snapshot::size(
            self.kind(),
            self.bands.each_ref().map(Peaking::snapshot_state),
        )
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, DspSnapshotError> {
        snapshot::write(
            self.kind(),
            self.bands.each_ref().map(Peaking::snapshot_state),
            output,
        )
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let [low, low_mid, high_mid, high] = snapshot::read(self.kind(), input)?;
        self.bands = [
            Peaking::from_snapshot_state(low)?,
            Peaking::from_snapshot_state(low_mid)?,
            Peaking::from_snapshot_state(high_mid)?,
            Peaking::from_snapshot_state(high)?,
        ];
        Ok(())
    }

    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        sample_rate: u32,
        _sidechain: Option<crate::dsp::DspSidechain<'_>>,
    ) {
        for band in &mut self.bands {
            band.process(buffer, frames, channels, sample_rate, None);
        }
    }
    fn reset(&mut self) {
        for band in &mut self.bands {
            band.reset();
        }
    }
    fn tail_samples(&self) -> usize {
        0
    }
    fn set_param(&mut self, index: usize, value: crate::dsp::DspValue<'_>) -> bool {
        let Some(value) = clamp_param(Self::PARAMS, index, value) else {
            return false;
        };
        self.bands[index / 3].set_param(index % 3, value.into())
    }
    fn param(&self, index: usize) -> Option<crate::dsp::DspValue<'_>> {
        self.bands.get(index / 3)?.param(index % 3)
    }
    fn params(&self) -> &'static [DspParam] {
        Self::PARAMS
    }
    fn name(&self) -> &'static str {
        DspEffectKind::Eq.name()
    }
    fn kind(&self) -> DspEffectKind {
        DspEffectKind::Eq
    }
}
