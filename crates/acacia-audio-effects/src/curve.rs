use serde::{Deserialize, Serialize};

/// How a fade, an automation curve or a layer crossfade moves between two values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CurveShape {
    #[default]
    Linear,
    /// Starts slow: the square of the progress.
    EaseIn,
    /// Settles slowly: `EaseIn` mirrored.
    EaseOut,
    SCurve,
    /// Rises fast and settles, over one decade.
    Log,
    /// Starts slow and rises late, over one decade.
    Exponential,
    /// Holds the left value until the next point.
    Constant,
}

/// What the engine evaluates of a [`CurveShape`].
pub trait CurveShapeInternal {
    /// Whether this is the default shape, which documents leave out.
    fn is_linear(&self) -> bool;

    /// Progress along the shape at `t` in `0..=1`, which meets 0 and 1 at the
    /// ends. Input outside the range holds the nearest end.
    ///
    /// `Log` and `Exponential` are inverses over one decade: `Log` rises fast
    /// and settles, `Exponential` starts slow and rises late.
    fn sample(self, t: f64) -> f64;
}

impl CurveShapeInternal for CurveShape {
    fn is_linear(&self) -> bool {
        *self == Self::Linear
    }

    fn sample(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EaseIn => t * t,
            Self::EaseOut => t * (2.0 - t),
            Self::Log => (1.0 + 9.0 * t).log10(),
            Self::Exponential => (10f64.powf(t) - 1.0) / 9.0,
            Self::SCurve => t * t * (3.0 - 2.0 * t),
            Self::Constant => {
                if t < 1.0 {
                    0.0
                } else {
                    1.0
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/curve.rs"]
mod tests;
