use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};

use crate::error::AudioError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomationTarget {
    Volume,
    PlaybackRate,
    /// Semitone offset added to local and inherited transposition. Uses the
    /// named event/global parameter or built-in (including Speed), evaluated
    /// during event updates; the final pitch is clamped to -24..24.
    Transposition,
    EffectParam {
        slot: u8,
        index: u8,
    },
    SendLevel {
        target_bus: String,
    },
}

/// Piecewise-linear curve from a parameter value to a target property.
/// Points are kept sorted by x so `evaluate` can walk them in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Automation {
    pub parameter: String,
    pub target: AutomationTarget,
    #[serde(deserialize_with = "deserialize_points")]
    points: Vec<(f32, f32)>,
}

impl Automation {
    pub fn new(
        parameter: impl Into<String>,
        target: AutomationTarget,
        points: Vec<(f32, f32)>,
    ) -> Result<Self, AudioError> {
        validate_points(&points)?;
        Ok(Self {
            parameter: parameter.into(),
            target,
            points,
        })
    }

    pub fn points(&self) -> &[(f32, f32)] {
        &self.points
    }

    /// Curve value at `x`, held at the first point below it and at the last
    /// point above it.
    pub fn evaluate(&self, x: f32) -> f32 {
        let first = self.points[0];
        let last = self.points[self.points.len() - 1];
        if x <= first.0 {
            return first.1;
        }
        if x >= last.0 {
            return last.1;
        }
        for pair in self.points.windows(2) {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            if x < x1 {
                let t = (f64::from(x) - f64::from(x0)) / (f64::from(x1) - f64::from(x0));
                // Clamping keeps rounding from pushing the value past the
                // segment ends, which keeps the curve monotone across a point.
                return (f64::from(y0) + (f64::from(y1) - f64::from(y0)) * t)
                    .clamp(f64::from(y0.min(y1)), f64::from(y0.max(y1)))
                    as f32;
            }
        }
        last.1
    }
}

fn validate_points(points: &[(f32, f32)]) -> Result<(), AudioError> {
    if points.is_empty() {
        return Err(AudioError::InvalidEvent(
            "points: must hold at least one point".to_string(),
        ));
    }
    for (index, (x, y)) in points.iter().enumerate() {
        if !(x.is_finite() && y.is_finite()) {
            return Err(AudioError::InvalidEvent(format!(
                "points[{index}]: ({x}, {y}) must be finite"
            )));
        }
        if let Some((previous, _)) = index.checked_sub(1).map(|earlier| points[earlier])
            && *x <= previous
        {
            return Err(AudioError::InvalidEvent(format!(
                "points[{index}].x: {x} must be greater than the previous x {previous}; \
                     points are sorted by x"
            )));
        }
    }
    Ok(())
}

fn deserialize_points<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<(f32, f32)>, D::Error> {
    let points = Vec::<(f32, f32)>::deserialize(deserializer)?;
    validate_points(&points).map_err(D::Error::custom)?;
    Ok(points)
}

#[cfg(test)]
#[path = "../tests/event/automation/mod.rs"]
mod tests;
