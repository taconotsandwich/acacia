use acacia_ecs::Component;
use serde::{Deserialize, Serialize};
use std::fmt;

/// A homogeneous fog medium, independent of renderer quality.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Component)]
#[component(name = "VolumetricFog", enableable)]
#[serde(try_from = "FogFields")]
pub struct VolumetricFog {
    /// Dimensionless density multiplier.
    pub density: f32,
    /// Scattering coefficient at unit density, per metre.
    pub scattering: f32,
    /// Absorption coefficient at unit density, per metre.
    pub absorption: f32,
    /// Henyey-Greenstein asymmetry in [-0.99, 0.99].
    pub anisotropy: f32,
}

impl Default for VolumetricFog {
    fn default() -> Self {
        Self {
            density: 0.02,
            scattering: 0.5,
            absorption: 0.1,
            anisotropy: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidVolumetricFog(pub &'static str);

impl fmt::Display for InvalidVolumetricFog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid VolumetricFog {}", self.0)
    }
}
impl std::error::Error for InvalidVolumetricFog {}

impl VolumetricFog {
    #[doc(hidden)]
    pub fn validate(&self) -> Result<(), InvalidVolumetricFog> {
        for (field, value) in [
            ("density", self.density),
            ("scattering", self.scattering),
            ("absorption", self.absorption),
        ] {
            if !value.is_finite() || value < 0.0 {
                return Err(InvalidVolumetricFog(field));
            }
        }
        if !self.anisotropy.is_finite() || !(-0.99..=0.99).contains(&self.anisotropy) {
            return Err(InvalidVolumetricFog("anisotropy"));
        }
        if !((self.scattering + self.absorption) * self.density).is_finite() {
            return Err(InvalidVolumetricFog("extinction"));
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(default)]
struct FogFields {
    density: f32,
    scattering: f32,
    absorption: f32,
    anisotropy: f32,
}
impl Default for FogFields {
    fn default() -> Self {
        let fog = VolumetricFog::default();
        Self {
            density: fog.density,
            scattering: fog.scattering,
            absorption: fog.absorption,
            anisotropy: fog.anisotropy,
        }
    }
}
impl TryFrom<FogFields> for VolumetricFog {
    type Error = InvalidVolumetricFog;
    fn try_from(fields: FogFields) -> Result<Self, Self::Error> {
        let fog = Self {
            density: fields.density,
            scattering: fields.scattering,
            absorption: fields.absorption,
            anisotropy: fields.anisotropy,
        };
        fog.validate()?;
        Ok(fog)
    }
}
