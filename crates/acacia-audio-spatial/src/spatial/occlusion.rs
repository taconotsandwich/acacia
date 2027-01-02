use acacia_audio_core::engine::Validate;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct AudioOcclusion {
    pub occlusion: f32,
    pub obstruction: f32,
}

impl AudioOcclusion {
    /// Replaces [`Self::occlusion`].
    pub fn with_occlusion(mut self, occlusion: f32) -> Self {
        self.occlusion = occlusion;
        self
    }

    /// Replaces [`Self::obstruction`].
    pub fn with_obstruction(mut self, obstruction: f32) -> Self {
        self.obstruction = obstruction;
        self
    }
}

impl Validate for AudioOcclusion {
    fn validate(&self) -> Result<(), acacia_audio_core::AudioError> {
        let params = self;
        if [params.occlusion, params.obstruction]
            .into_iter()
            .all(|v| v.is_finite() && (0.0..=1.0).contains(&v))
        {
            Ok(())
        } else {
            Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "occlusion",
                reason: "occlusion and obstruction must be finite and in 0..=1",
            })
        }
    }
}

#[derive(Debug)]
pub struct OcclusionFilter {
    history: [f32; acacia_audio_core::MAX_AUDIO_CHANNELS],
    coefficient: f32,
    gain: f32,
}

impl Default for OcclusionFilter {
    fn default() -> Self {
        Self {
            history: [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS],
            coefficient: 0.0,
            gain: 0.0,
        }
    }
}

impl OcclusionFilter {
    pub fn recorded(&self) -> RecordedOcclusionFilter<&[f32]> {
        RecordedOcclusionFilter {
            history: &self.history,
            coefficient: self.coefficient,
            gain: self.gain,
        }
    }
    pub fn configure(&mut self, params: AudioOcclusion, sample_rate: u32) {
        let amount = |value: f32| {
            if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 }
        };
        let occlusion = amount(params.occlusion);
        let obstruction = amount(params.obstruction);
        let cutoff = (22000.0 - 21500.0 * occlusion).min(22000.0 - 20000.0 * obstruction);
        self.coefficient = if occlusion == 0.0 && obstruction == 0.0 {
            0.0
        } else {
            (-std::f32::consts::TAU * cutoff.min(sample_rate as f32 * 0.49) / sample_rate.max(1) as f32).exp()
        };
        self.gain = (1.0 - 0.65 * occlusion) * (1.0 - 0.4 * obstruction);
    }

    pub fn process(&mut self, input: f32, channel: usize) -> f32 {
        let input = if input.is_finite() { input } else { 0.0 };
        let Some(history) = self.history.get_mut(channel) else {
            return input * self.gain;
        };
        *history = input + self.coefficient * (*history - input);
        *history * self.gain
    }

    pub fn reset(&mut self) {
        self.history.fill(0.0);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedOcclusionFilter<H = Vec<f32>> {
    pub history: H,
    pub coefficient: f32,
    pub gain: f32,
}

impl RecordedOcclusionFilter {}

pub trait RecordedOcclusionFilterInternal: Sized {
    fn prepare(self) -> Result<OcclusionFilter, acacia_audio_core::AudioError>;
}

impl RecordedOcclusionFilterInternal for RecordedOcclusionFilter {
    fn prepare(self) -> Result<OcclusionFilter, acacia_audio_core::AudioError> {
        if self.history.len() != acacia_audio_core::MAX_AUDIO_CHANNELS
            || !self.history.iter().all(|value| value.is_finite())
            || !(0.0..=1.0).contains(&self.coefficient)
            || !(0.0..=1.0).contains(&self.gain)
        {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "recorded occlusion filter",
                reason: "invalid history, coefficient, or gain",
            });
        }
        Ok(OcclusionFilter {
            history: self.history.try_into().expect("validated channels"),
            coefficient: self.coefficient,
            gain: self.gain,
        })
    }
}
