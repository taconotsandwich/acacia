use acacia_ecs::Component;
use serde::{Deserialize, Serialize};

/// A homogeneous fog medium, independent of renderer quality.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Component)]
#[component(name = "VolumetricFog", enableable)]
#[serde(try_from = "FogFields")]
pub struct VolumetricFog {
    /// Dimensionless density multiplier.
    pub(crate) density: f32,
    /// Scattering coefficient at unit density, per metre.
    pub(crate) scattering: f32,
    /// Absorption coefficient at unit density, per metre.
    pub(crate) absorption: f32,
    /// Henyey-Greenstein asymmetry in [-0.99, 0.99].
    pub(crate) anisotropy: f32,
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

/// A [`VolumetricFog`] field outside the values the medium accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("VolumetricFog {field} must be {requirement}")]
#[non_exhaustive]
pub struct InvalidVolumetricFog {
    /// The offending field.
    pub field: &'static str,
    /// What the field must be.
    pub requirement: &'static str,
}

impl VolumetricFog {
    pub fn density(&self) -> f32 {
        self.density
    }

    pub fn set_density(&mut self, density: f32) -> Result<(), InvalidVolumetricFog> {
        self.replace(Self { density, ..*self })
    }

    pub fn with_density(mut self, density: f32) -> Result<Self, InvalidVolumetricFog> {
        self.set_density(density)?;
        Ok(self)
    }

    pub fn scattering(&self) -> f32 {
        self.scattering
    }

    pub fn set_scattering(&mut self, scattering: f32) -> Result<(), InvalidVolumetricFog> {
        self.replace(Self { scattering, ..*self })
    }

    pub fn with_scattering(mut self, scattering: f32) -> Result<Self, InvalidVolumetricFog> {
        self.set_scattering(scattering)?;
        Ok(self)
    }

    pub fn absorption(&self) -> f32 {
        self.absorption
    }

    pub fn set_absorption(&mut self, absorption: f32) -> Result<(), InvalidVolumetricFog> {
        self.replace(Self { absorption, ..*self })
    }

    pub fn with_absorption(mut self, absorption: f32) -> Result<Self, InvalidVolumetricFog> {
        self.set_absorption(absorption)?;
        Ok(self)
    }

    pub fn anisotropy(&self) -> f32 {
        self.anisotropy
    }

    pub fn set_anisotropy(&mut self, anisotropy: f32) -> Result<(), InvalidVolumetricFog> {
        self.replace(Self { anisotropy, ..*self })
    }

    pub fn with_anisotropy(mut self, anisotropy: f32) -> Result<Self, InvalidVolumetricFog> {
        self.set_anisotropy(anisotropy)?;
        Ok(self)
    }

    /// Take `next` when every field of it is accepted, else change nothing.
    fn replace(&mut self, next: Self) -> Result<(), InvalidVolumetricFog> {
        next.validate()?;
        *self = next;
        Ok(())
    }

    pub(crate) fn validate(&self) -> Result<(), InvalidVolumetricFog> {
        let fail = |field, requirement| Err(InvalidVolumetricFog { field, requirement });
        for (field, value) in [
            ("density", self.density),
            ("scattering", self.scattering),
            ("absorption", self.absorption),
        ] {
            if !value.is_finite() || value < 0.0 {
                return fail(field, "finite and non-negative");
            }
        }
        if !self.anisotropy.is_finite() || !(-0.99..=0.99).contains(&self.anisotropy) {
            return fail("anisotropy", "in [-0.99, 0.99]");
        }
        if !((self.scattering + self.absorption) * self.density).is_finite() {
            return fail("density", "small enough to keep the derived extinction finite");
        }
        Ok(())
    }
}

/// Every field of a [`VolumetricFog`] medium, checked together when it becomes
/// one: its coefficients must give a finite extinction.
#[derive(Deserialize)]
#[serde(default)]
pub struct FogFields {
    pub density: f32,
    pub scattering: f32,
    pub absorption: f32,
    pub anisotropy: f32,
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
