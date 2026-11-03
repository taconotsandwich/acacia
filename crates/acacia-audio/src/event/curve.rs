use serde::{Deserialize, Serialize};

/// How an automation curve or layer crossfade moves between two values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurveShape {
    #[default]
    Linear,
    Log,
    Exponential,
    SCurve,
    /// Holds the left value until the next point.
    Constant,
}

impl CurveShape {
    pub fn is_linear(&self) -> bool {
        *self == Self::Linear
    }
}
