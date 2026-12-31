use super::biquad::FilterState;
use super::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectProcessor, AudioProcessorSnapshotError, Peaking, clamp_param,
    snapshot,
};
use std::f32::consts::FRAC_1_SQRT_2;

/// The bands run in table order. `sub` and `air` came after the first four, and
/// stay out of the signal path while transparent, so that a configuration using
/// only the first four renders and saves exactly as the four-band effect did.
pub struct Eq {
    bands: [Peaking; 6],
}

const ORIGINAL_BANDS: usize = 4;

impl Eq {
    pub const PARAMS: &'static [AudioEffectParameterInfo] = &[
        AudioEffectParameterInfo::new("low_frequency", 10.0, 20_000.0, 100.0),
        AudioEffectParameterInfo::new("low_q", 0.1, 20.0, FRAC_1_SQRT_2),
        AudioEffectParameterInfo::new("low_gain_db", -24.0, 24.0, 0.0),
        AudioEffectParameterInfo::new("low_mid_frequency", 10.0, 20_000.0, 500.0),
        AudioEffectParameterInfo::new("low_mid_q", 0.1, 20.0, FRAC_1_SQRT_2),
        AudioEffectParameterInfo::new("low_mid_gain_db", -24.0, 24.0, 0.0),
        AudioEffectParameterInfo::new("high_mid_frequency", 10.0, 20_000.0, 2_500.0),
        AudioEffectParameterInfo::new("high_mid_q", 0.1, 20.0, FRAC_1_SQRT_2),
        AudioEffectParameterInfo::new("high_mid_gain_db", -24.0, 24.0, 0.0),
        AudioEffectParameterInfo::new("high_frequency", 10.0, 20_000.0, 10_000.0),
        AudioEffectParameterInfo::new("high_q", 0.1, 20.0, FRAC_1_SQRT_2),
        AudioEffectParameterInfo::new("high_gain_db", -24.0, 24.0, 0.0),
        AudioEffectParameterInfo::new("sub_frequency", 10.0, 20_000.0, 40.0),
        AudioEffectParameterInfo::new("sub_q", 0.1, 20.0, FRAC_1_SQRT_2),
        AudioEffectParameterInfo::new("sub_gain_db", -24.0, 24.0, 0.0),
        AudioEffectParameterInfo::new("air_frequency", 10.0, 20_000.0, 16_000.0),
        AudioEffectParameterInfo::new("air_q", 0.1, 20.0, FRAC_1_SQRT_2),
        AudioEffectParameterInfo::new("air_gain_db", -24.0, 24.0, 0.0),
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
    pub const SUB_FREQUENCY: usize = 12;
    pub const SUB_Q: usize = 13;
    pub const SUB_GAIN_DB: usize = 14;
    pub const AIR_FREQUENCY: usize = 15;
    pub const AIR_Q: usize = 16;
    pub const AIR_GAIN_DB: usize = 17;

    pub fn new(sample_rate: u32) -> Self {
        Self {
            bands: std::array::from_fn(|band| Self::default_band(band, sample_rate)),
        }
    }

    fn default_band(band: usize, sample_rate: u32) -> Peaking {
        let mut filter = Peaking::new(sample_rate);
        for (index, param) in Self::PARAMS[band * 3..band * 3 + 3].iter().enumerate() {
            filter.set_param(index, crate::engine::default_value(param));
        }
        filter
    }

    fn band_is_pristine(&self, band: usize) -> bool {
        let filter = &self.bands[band];
        let params = &Self::PARAMS[band * 3..band * 3 + 3];
        filter.is_idle()
            && params.iter().enumerate().all(|(index, param)| {
                filter.param(index).and_then(|value| crate::engine::float_value(&value))
                    == crate::engine::float_value(&crate::engine::default_value(param))
            })
    }

    /// Bands that were never used leave no trace, so such an effect writes
    /// the four-band layout, and that layout restores with them at rest.
    fn snapshot_state(&self) -> impl serde::Serialize + '_ {
        let [low, low_mid, high_mid, high, sub, air] = self.bands.each_ref();
        let original = [low, low_mid, high_mid, high].map(Peaking::snapshot_state);
        let added = !(ORIGINAL_BANDS..self.bands.len()).all(|band| self.band_is_pristine(band));
        let added = added.then(|| [sub, air].map(Peaking::snapshot_state));
        (original, snapshot::Trailer(added))
    }
}

impl AudioEffectProcessor for Eq {
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), self.snapshot_state())
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), self.snapshot_state(), output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        type Band = FilterState<Vec<[f32; 2]>>;
        let mut reader = snapshot::Reader::new(self.kind(), input)?;
        let [low, low_mid, high_mid, high]: [Band; ORIGINAL_BANDS] = reader.read()?;
        let added: Option<[Band; 2]> = if reader.remaining().is_empty() {
            None
        } else {
            Some(reader.read()?)
        };
        reader.finish()?;
        let low = Peaking::from_snapshot_state(low)?;
        let rate = low.sample_rate();
        let [sub, air] = match added {
            Some([sub, air]) => [Peaking::from_snapshot_state(sub)?, Peaking::from_snapshot_state(air)?],
            None => [Self::default_band(4, rate), Self::default_band(5, rate)],
        };
        self.bands = [
            low,
            Peaking::from_snapshot_state(low_mid)?,
            Peaking::from_snapshot_state(high_mid)?,
            Peaking::from_snapshot_state(high)?,
            sub,
            air,
        ];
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
        let (original, added) = self.bands.split_at_mut(ORIGINAL_BANDS);
        for band in original {
            band.process(buffer, frames, channels, sample_rate, None);
        }
        for band in added {
            if !band.is_transparent() {
                band.process(buffer, frames, channels, sample_rate, None);
            }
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
    fn set_param(&mut self, index: usize, value: crate::effects::AudioEffectParameterValue<'_>) -> bool {
        let Some(value) = clamp_param(Self::PARAMS, index, value) else {
            return false;
        };
        self.bands[index / 3].set_param(index % 3, value.into())
    }
    fn param(&self, index: usize) -> Option<crate::effects::AudioEffectParameterValue<'_>> {
        self.bands.get(index / 3)?.param(index % 3)
    }
    fn params(&self) -> &'static [AudioEffectParameterInfo] {
        Self::PARAMS
    }
    fn name(&self) -> &'static str {
        crate::engine::effect_name(AudioEffectKind::Eq)
    }
    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Eq
    }
}
