use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FadeShape {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    SCurve,
}

impl FadeShape {
    pub fn sample(self, t: f32) -> f32 {
        let ease = match self {
            Self::Linear => acacia_curve::Ease::Linear,
            Self::EaseIn => acacia_curve::Ease::InQuad,
            Self::EaseOut => acacia_curve::Ease::OutQuad,
            Self::SCurve => acacia_curve::Ease::SMOOTH_STEP,
        };
        ease.evaluate(t)
    }
}

#[cfg(test)]
#[path = "tests/fade_shape.rs"]
mod tests;
