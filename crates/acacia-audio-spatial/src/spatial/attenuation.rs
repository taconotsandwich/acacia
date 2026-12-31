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
pub struct AudioAttenuation {
    pub min_distance: f32,
    pub max_distance: f32,
    pub model: AudioAttenuationMode,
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
