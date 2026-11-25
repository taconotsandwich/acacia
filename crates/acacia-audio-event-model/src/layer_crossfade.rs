use serde::{Deserialize, Serialize};

use acacia_audio_core::AudioError;
use acacia_audio_effects::CurveShape;

/// The range of a parameter over which one blend layer sounds. The layer is
/// silent outside `start..=end` and at full level between `start + fade_in`
/// and `end - fade_out`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerCrossfade {
    pub parameter: String,
    pub start: f32,
    pub end: f32,
    #[serde(default)]
    pub fade_in: f32,
    #[serde(default)]
    pub fade_out: f32,
    #[serde(default, skip_serializing_if = "CurveShape::is_linear")]
    pub shape: CurveShape,
}

impl LayerCrossfade {
    test_access! {

        pub(super) fn validate(&self) -> Result<(), AudioError> {
            let invalid = |reason: &str| Err(AudioError::InvalidEvent(reason.into()));
            if self.parameter.is_empty() {
                return invalid("parameter: must not be empty");
            }
            if !(self.start.is_finite() && self.end.is_finite() && self.start < self.end) {
                return invalid("start: must be finite and below end");
            }
            if !(self.fade_in.is_finite() && self.fade_in >= 0.0)
                || !(self.fade_out.is_finite() && self.fade_out >= 0.0)
            {
                return invalid("fade_in: fades must be finite and non-negative");
            }
            if f64::from(self.fade_in) + f64::from(self.fade_out)
                > f64::from(self.end) - f64::from(self.start)
            {
                return invalid("fade_in: fades must fit inside the range");
            }
            Ok(())
        }
    }
}

pub trait LayerCrossfadeInternal: Sized {
    /// The layer's gain at this value of the parameter.
    fn gain(&self, value: f32) -> f32;
}

impl LayerCrossfadeInternal for LayerCrossfade {
    /// The layer's gain at this value of the parameter.
    fn gain(&self, value: f32) -> f32 {
        if !(self.start..=self.end).contains(&value) {
            return 0.0;
        }
        let rise = if self.fade_in > 0.0 {
            (value - self.start) / self.fade_in
        } else {
            1.0
        };
        let fall = if self.fade_out > 0.0 {
            (self.end - value) / self.fade_out
        } else {
            1.0
        };
        self.shape.sample(f64::from(rise.min(fall))) as f32
    }
}
