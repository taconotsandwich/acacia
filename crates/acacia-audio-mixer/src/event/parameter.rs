use std::fmt::Display;

use bitflags::bitflags;
use serde::{Deserialize, Serialize};

use acacia_audio_core::error::AudioError;

bitflags! {
    /// Behaviour flags on a parameter definition.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
    pub struct ParameterFlags: u8 {
        /// Shared by every instance of the event instead of held per instance.
        const GLOBAL = 0b0001;
        /// Written by the engine; game code cannot set it.
        const READ_ONLY = 0b0010;
        /// Moves toward a new value at a limited rate instead of jumping.
        const VELOCITY = 0b0100;
        /// Keeps its value while the instance stops instead of resetting.
        const HOLD_ON_STOP = 0b1000;
        /// Held per game object and shared by that object's instances, falling
        /// back to the global value. Excludes `GLOBAL`.
        const OWNER = 0b1_0000;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ParameterKind {
    Continuous { min: f32, max: f32, default: f32 },
    Discrete { min: i32, max: i32, default: i32 },
    Labeled { labels: Vec<String>, default: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParameterDefinition {
    pub name: String,
    pub kind: ParameterKind,
    #[serde(default)]
    pub flags: ParameterFlags,
}

impl ParameterDefinition {
    pub fn validate(&self) -> Result<(), AudioError> {
        if self.name.is_empty() {
            return Err(AudioError::InvalidEvent(
                "name: must not be empty".to_string(),
            ));
        }
        if self
            .flags
            .contains(ParameterFlags::GLOBAL | ParameterFlags::OWNER)
        {
            return Err(AudioError::InvalidEvent(
                "flags: a parameter cannot be both global and owner scoped".to_string(),
            ));
        }
        match &self.kind {
            ParameterKind::Continuous { min, max, default } => {
                if !(min.is_finite() && max.is_finite() && default.is_finite()) {
                    return Err(AudioError::InvalidEvent(
                        "kind: min, max and default must be finite".to_string(),
                    ));
                }
                validate_range(*min, *max, *default)
            }
            ParameterKind::Discrete { min, max, default } => validate_range(*min, *max, *default),
            ParameterKind::Labeled { labels, default } => {
                if labels.is_empty() {
                    return Err(AudioError::InvalidEvent(
                        "kind.labels: must hold at least one label".to_string(),
                    ));
                }
                if let Some(index) = labels.iter().position(String::is_empty) {
                    return Err(AudioError::InvalidEvent(format!(
                        "kind.labels[{index}]: must not be empty"
                    )));
                }
                if *default as usize >= labels.len() {
                    return Err(AudioError::InvalidEvent(format!(
                        "kind.default: {default} is not an index into {} labels",
                        labels.len()
                    )));
                }
                Ok(())
            }
        }
    }
}

/// The labels of a parameter that data selects from by name.
pub fn labeled_parameter<'a>(
    parameters: &'a [ParameterDefinition],
    name: &str,
) -> Result<&'a [String], AudioError> {
    match parameters.iter().find(|parameter| parameter.name == name) {
        Some(ParameterDefinition {
            kind: ParameterKind::Labeled { labels, .. },
            ..
        }) => Ok(labels),
        Some(_) => Err(AudioError::InvalidEvent(format!(
            "parameter: '{name}' must be a labeled parameter"
        ))),
        None => Err(AudioError::InvalidEvent(format!(
            "parameter: unknown parameter '{name}'"
        ))),
    }
}

fn validate_range<T: PartialOrd + Display + Copy>(
    min: T,
    max: T,
    default: T,
) -> Result<(), AudioError> {
    if max < min {
        return Err(AudioError::InvalidEvent(format!(
            "kind.max: {max} is below min {min}"
        )));
    }
    if !(min..=max).contains(&default) {
        return Err(AudioError::InvalidEvent(format!(
            "kind.default: {default} is outside [{min}, {max}]"
        )));
    }
    Ok(())
}

/// Parameters the engine writes on every spatialised instance. Automation
/// may reference them without the event defining them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinParameter {
    Distance,
    Direction,
    Elevation,
    Speed,
}

impl BuiltinParameter {
    pub const ALL: [Self; 4] = [
        Self::Distance,
        Self::Direction,
        Self::Elevation,
        Self::Speed,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Distance => "Distance",
            Self::Direction => "Direction",
            Self::Elevation => "Elevation",
            Self::Speed => "Speed",
        }
    }

    pub fn from_name(name: &str) -> Result<Self, AudioError> {
        Self::ALL
            .into_iter()
            .find(|builtin| builtin.name() == name)
            .ok_or_else(|| {
                AudioError::InvalidEvent(format!(
                    "builtin_parameter.name: unknown built-in parameter '{name}'"
                ))
            })
    }

    /// Value range as `(min, max)`. Distance is bounded by the instance's
    /// spatial max distance and speed by nothing, so both report an infinite
    /// maximum here.
    pub fn range(self) -> (f32, f32) {
        match self {
            Self::Distance => (0.0, f32::INFINITY),
            Self::Direction => (-180.0, 180.0),
            Self::Elevation => (-90.0, 90.0),
            Self::Speed => (0.0, f32::INFINITY),
        }
    }
}

#[cfg(test)]
#[path = "../tests/event/parameter/mod.rs"]
mod tests;
