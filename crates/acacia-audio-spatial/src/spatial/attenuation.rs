use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
use serde::{Deserialize, Serialize};

/// The gain of a custom falloff at one distance. Documents author it as a
/// `[distance, gain]` pair.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(from = "(f32, f32)", into = "(f32, f32)")]
pub struct AudioAttenuationPoint {
    pub distance: f32,
    pub gain: f32,
}

impl From<(f32, f32)> for AudioAttenuationPoint {
    fn from((distance, gain): (f32, f32)) -> Self {
        Self { distance, gain }
    }
}

impl From<AudioAttenuationPoint> for (f32, f32) {
    fn from(point: AudioAttenuationPoint) -> Self {
        (point.distance, point.gain)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum AudioAttenuationMode {
    Linear,
    Inverse,
    #[default]
    InverseSquared,
    Logarithmic,
    /// Points in rising distance, linearly interpolated.
    Custom {
        curve: Vec<AudioAttenuationPoint>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AudioAttenuation {
    pub min_distance: f32,
    pub max_distance: f32,
    pub model: AudioAttenuationMode,
}

impl AudioAttenuation {
    /// Replaces [`Self::min_distance`].
    pub fn with_min_distance(mut self, min_distance: f32) -> Self {
        self.min_distance = min_distance;
        self
    }

    /// Replaces [`Self::max_distance`].
    pub fn with_max_distance(mut self, max_distance: f32) -> Self {
        self.max_distance = max_distance;
        self
    }

    /// Replaces [`Self::model`].
    pub fn with_model(mut self, model: AudioAttenuationMode) -> Self {
        self.model = model;
        self
    }
}

impl Default for AudioAttenuation {
    fn default() -> Self {
        Self {
            min_distance: 1.0,
            max_distance: 100.0,
            model: AudioAttenuationMode::InverseSquared,
        }
    }
}

impl Validate for AudioAttenuationMode {
    fn validate(&self) -> Result<(), AudioError> {
        match self {
            Self::Custom { curve } => validate_curve(curve.iter().map(|point| (point.distance, point.gain))),
            _ => Ok(()),
        }
    }
}

impl Validate for AudioAttenuation {
    fn validate(&self) -> Result<(), AudioError> {
        validate_distances(self.min_distance, self.max_distance)?;
        self.model.validate()
    }
}

/// Refuse distances a falloff cannot run between.
pub fn validate_distances(min: f32, max: f32) -> Result<(), AudioError> {
    if !min.is_finite() || min <= 0.0 || !max.is_finite() || max <= min {
        return Err(invalid("distances must be finite with 0 < min < max"));
    }
    Ok(())
}

/// Refuse a custom curve, given as distances and gains, that is out of order
/// or out of range.
pub fn validate_curve(points: impl IntoIterator<Item = (f32, f32)>) -> Result<(), AudioError> {
    let mut previous = -1.0;
    for (distance, gain) in points {
        if !distance.is_finite() || distance < 0.0 || distance <= previous || !(0.0..=1.0).contains(&gain) {
            return Err(invalid(
                "points require finite, increasing non-negative distances and gains in 0..=1",
            ));
        }
        previous = distance;
    }
    Ok(())
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "attenuation",
        reason,
    }
}

impl AsRef<AudioAttenuationMode> for AudioAttenuationMode {
    fn as_ref(&self) -> &AudioAttenuationMode {
        self
    }
}

#[cfg(test)]
#[path = "../tests/spatial/attenuation/mod.rs"]
mod tests;

pub trait AttenuationModelInternal: Sized {
    fn copy_storage_bytes(&self) -> usize;
}

impl AttenuationModelInternal for AudioAttenuationMode {
    fn copy_storage_bytes(&self) -> usize {
        match self {
            Self::Custom { curve } => std::mem::size_of_val(curve.as_slice()),
            _ => 0,
        }
    }
}
