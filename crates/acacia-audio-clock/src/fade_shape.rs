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

#[cfg(test)]
#[path = "tests/fade_shape.rs"]
mod tests;
