use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};

use super::{CurveShape, Instrument};
use crate::dsp::chain::MAX_EFFECTS;
use crate::error::AudioError;

/// The bus every other bus ends at, which sends to nothing.
pub const MASTER_BUS: &str = "Master";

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
    /// Gain of one layer of a layered instrument, multiplying its authored volume.
    LayerVolume {
        layer: u8,
    },
    /// Playback rate of one layer of a layered instrument.
    LayerPlaybackRate {
        layer: u8,
    },
    /// Bus state is shared by every instance, so the three bus targets belong
    /// to the project table `AudioBusBindings`, driven by a global parameter.
    /// An event refuses them.
    BusVolume {
        bus: String,
    },
    BusSendLevel {
        bus: String,
        target_bus: String,
    },
    BusEffectParam {
        bus: String,
        slot: u8,
        index: u8,
    },
}

impl AutomationTarget {
    /// Check what the target needs from the event, which plays on `bus`, for a
    /// curve through `points`. A target the mixer refuses when the curve
    /// applies would fail every update of a playing instance.
    pub(super) fn validate(
        &self,
        instrument: &Instrument,
        bus: &str,
        points: &[(f32, f32)],
    ) -> Result<(), AudioError> {
        let invalid = |reason: &str| Err(AudioError::InvalidEvent(reason.into()));
        match self {
            Self::Volume | Self::PlaybackRate | Self::Transposition => Ok(()),
            Self::EffectParam { slot, .. } if usize::from(*slot) >= MAX_EFFECTS => {
                invalid(&format!(
                    "slot: a bus has effect slots 0 to {}; there is no slot {slot}",
                    MAX_EFFECTS - 1
                ))
            }
            Self::EffectParam { .. } => Ok(()),
            Self::SendLevel { target_bus } => {
                if target_bus == bus {
                    invalid(&format!("target_bus: bus '{bus}' cannot send to itself"))
                } else if bus == MASTER_BUS {
                    invalid(&format!(
                        "target_bus: the {MASTER_BUS} bus has no sends, so this event cannot \
                         drive one"
                    ))
                } else if points.iter().any(|(_, level)| *level < 0.0) {
                    invalid("points: a send level cannot be negative")
                } else {
                    Ok(())
                }
            }
            Self::LayerVolume { layer } | Self::LayerPlaybackRate { layer } => {
                let count = match instrument {
                    Instrument::Layered { layers } => layers.len(),
                    Instrument::Command { .. }
                    | Instrument::Snapshot { .. }
                    | Instrument::Nested { .. }
                    | Instrument::Single { .. }
                    | Instrument::Multi { .. }
                    | Instrument::Scatterer { .. }
                    | Instrument::Programmer { .. }
                    | Instrument::Switch(_)
                    | Instrument::Playlist(_)
                    | Instrument::MusicSwitch(_)
                    | Instrument::Dialogue(_) => 0,
                };
                if usize::from(*layer) >= count {
                    return invalid("layer: the instrument has no such layer");
                }
                Ok(())
            }
            Self::BusVolume { .. } | Self::BusSendLevel { .. } | Self::BusEffectParam { .. } => {
                invalid(
                    "bus: bus state is shared by every instance, so bus targets belong in the \
                     project bus binding table, not on an event",
                )
            }
        }
    }

    /// Check a row of the project bus binding table, the only home of bus targets.
    pub(super) fn validate_bus(&self) -> Result<(), AudioError> {
        let invalid = |reason: &str| Err(AudioError::InvalidEvent(reason.into()));
        match self {
            Self::BusVolume { bus } | Self::BusEffectParam { bus, .. } => {
                if bus.is_empty() {
                    return invalid("bus: must not be empty");
                }
                Ok(())
            }
            Self::BusSendLevel { bus, target_bus } => {
                if bus.is_empty() || target_bus.is_empty() {
                    return invalid("bus: source and target must not be empty");
                }
                if bus == target_bus {
                    return invalid("target_bus: a bus cannot send to itself");
                }
                Ok(())
            }
            Self::Volume
            | Self::PlaybackRate
            | Self::Transposition
            | Self::EffectParam { .. }
            | Self::SendLevel { .. }
            | Self::LayerVolume { .. }
            | Self::LayerPlaybackRate { .. } => {
                invalid("kind: the table only binds bus targets; other targets belong on an event")
            }
        }
    }
}

/// Curve from a parameter value to a target property, linear between points
/// unless `shape` says otherwise.
/// Points are kept sorted by x so `evaluate` can walk them in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Automation {
    pub parameter: String,
    pub target: AutomationTarget,
    #[serde(deserialize_with = "deserialize_points")]
    points: Vec<(f32, f32)>,
    #[serde(default, skip_serializing_if = "CurveShape::is_linear")]
    pub shape: CurveShape,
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
            shape: CurveShape::Linear,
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
                let t = self.shape.sample(t);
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
