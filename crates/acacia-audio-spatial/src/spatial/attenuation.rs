use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum AttenuationModel {
    Linear,
    Inverse,
    #[default]
    InverseSquared,
    Logarithmic,
    /// Custom curve: Vec of (distance, gain) pairs, linearly interpolated.
    Custom {
        curve: Vec<(f32, f32)>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attenuation {
    pub min_distance: f32,
    pub max_distance: f32,
    pub model: AttenuationModel,
}

impl Default for Attenuation {
    fn default() -> Self {
        Self {
            min_distance: 1.0,
            max_distance: 100.0,
            model: AttenuationModel::InverseSquared,
        }
    }
}

impl AttenuationModel {
    /// Evaluate attenuation at a given distance.
    /// Returns a gain value in [0.0, 1.0].
    pub fn evaluate(&self, distance: f32, min_distance: f32, max_distance: f32) -> f32 {
        let distance = distance.clamp(min_distance, max_distance);
        let range = max_distance - min_distance;
        if range <= 0.0 {
            return 1.0;
        }

        match self {
            AttenuationModel::Linear => 1.0 - (distance - min_distance) / range,
            AttenuationModel::Inverse => min_distance / distance,
            AttenuationModel::InverseSquared => {
                let ratio = min_distance / distance;
                ratio * ratio
            }
            AttenuationModel::Logarithmic => {
                let ln_ratio = (max_distance / min_distance).ln();
                if ln_ratio <= 0.0 {
                    return 1.0;
                }
                (1.0 - (distance / min_distance).ln() / ln_ratio).clamp(0.0, 1.0)
            }
            AttenuationModel::Custom { curve } => {
                if curve.is_empty() {
                    return 1.0;
                }
                if curve.len() == 1 {
                    return curve[0].1;
                }
                if distance <= curve[0].0 {
                    return curve[0].1;
                }
                if distance >= curve[curve.len() - 1].0 {
                    return curve[curve.len() - 1].1;
                }
                for i in 0..curve.len() - 1 {
                    let (d0, g0) = curve[i];
                    let (d1, g1) = curve[i + 1];
                    if distance >= d0 && distance <= d1 {
                        let t = (distance - d0) / (d1 - d0);
                        return g0 + t * (g1 - g0);
                    }
                }
                curve[curve.len() - 1].1
            }
        }
    }
}

impl AsRef<AttenuationModel> for AttenuationModel {
    fn as_ref(&self) -> &AttenuationModel {
        self
    }
}

#[cfg(test)]
#[path = "../tests/spatial/attenuation/mod.rs"]
mod tests;

pub trait AttenuationModelInternal: Sized {
    fn copy_storage_bytes(&self) -> usize;
}

impl AttenuationModelInternal for AttenuationModel {
    fn copy_storage_bytes(&self) -> usize {
        match self {
            Self::Custom { curve } => std::mem::size_of_val(curve.as_slice()),
            _ => 0,
        }
    }
}
