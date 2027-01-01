//! The authored atmosphere of a scene.

use acacia_core::Vector3;
use acacia_core::engine::ToGlam;
use acacia_ecs::Component;
use serde::{Deserialize, Serialize};

use crate::AtmosphereMedium;

/// Share of the aerosols' extinction they absorb rather than scatter:
/// Earth's measured ratio, a single-scattering albedo of about 0.9.
const MIE_ABSORPTION_PER_SCATTERING: f32 = 0.444 / 3.996;

/// The planet's atmosphere a scene sits in.
///
/// One per scene: the sky, the aerial perspective and the light that reaches
/// the ground all follow from it. Its presence also changes what a sun means:
/// with an atmosphere, a directional light's intensity is the illuminance
/// above it, and the atmosphere decides how much reaches the scene.
///
/// The defaults are Earth's clear sky. Heights are kilometres and
/// coefficients are per kilometre, the units of the published measurements,
/// except [`sea_level`](Self::sea_level), which is in scene metres.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
#[component(name = "Atmosphere", enableable)]
#[serde(try_from = "AtmosphereFields")]
pub struct Atmosphere {
    /// World Y of the planet's surface, m. The camera's altitude in the
    /// atmosphere is its height above this.
    pub(crate) sea_level: f32,
    /// Radius of the planet, km.
    pub(crate) planet_radius: f32,
    /// Height of the atmosphere above the surface, km.
    pub(crate) thickness: f32,
    /// Molecular scattering at the surface, per km, for the red, green and
    /// blue primaries. Its rise towards blue is what makes the sky blue.
    pub(crate) rayleigh: Vector3,
    /// Aerosol scattering at the surface at [`haze`](Self::haze) 1, per km.
    /// Aerosols also absorb, in Earth's proportion to what they scatter.
    pub(crate) mie: Vector3,
    /// Ozone absorption at the layer's peak, 25 km up, per km.
    pub(crate) ozone: Vector3,
    /// Multiplier on the aerosol density: 0 is perfectly clean air, 1 is
    /// Earth's clear sky, and more is a hazier, whiter sky.
    pub(crate) haze: f32,
    /// Diffuse reflectance of the ground under the atmosphere, in `[0, 1]`.
    pub(crate) ground_albedo: Vector3,
}

impl Default for Atmosphere {
    fn default() -> Self {
        let earth = AtmosphereMedium::EARTH;
        Self {
            sea_level: 0.0,
            planet_radius: earth.bottom_radius,
            thickness: earth.thickness(),
            rayleigh: earth.rayleigh_scattering,
            mie: earth.mie_scattering,
            ozone: earth.ozone_absorption,
            haze: 1.0,
            ground_albedo: earth.ground_albedo,
        }
    }
}

/// An [`Atmosphere`] field outside the values the medium accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Atmosphere {field} must be {requirement}")]
#[non_exhaustive]
pub struct InvalidAtmosphere {
    /// The offending field.
    pub field: &'static str,
    /// What the field must be.
    pub requirement: &'static str,
}

impl Atmosphere {
    pub fn sea_level(&self) -> f32 {
        self.sea_level
    }

    pub fn set_sea_level(&mut self, sea_level: f32) -> Result<(), InvalidAtmosphere> {
        self.replace(Self {
            sea_level,
            ..self.clone()
        })
    }

    pub fn with_sea_level(mut self, sea_level: f32) -> Result<Self, InvalidAtmosphere> {
        self.set_sea_level(sea_level)?;
        Ok(self)
    }

    pub fn planet_radius(&self) -> f32 {
        self.planet_radius
    }

    pub fn set_planet_radius(&mut self, planet_radius: f32) -> Result<(), InvalidAtmosphere> {
        self.replace(Self {
            planet_radius,
            ..self.clone()
        })
    }

    pub fn with_planet_radius(mut self, planet_radius: f32) -> Result<Self, InvalidAtmosphere> {
        self.set_planet_radius(planet_radius)?;
        Ok(self)
    }

    pub fn thickness(&self) -> f32 {
        self.thickness
    }

    pub fn set_thickness(&mut self, thickness: f32) -> Result<(), InvalidAtmosphere> {
        self.replace(Self {
            thickness,
            ..self.clone()
        })
    }

    pub fn with_thickness(mut self, thickness: f32) -> Result<Self, InvalidAtmosphere> {
        self.set_thickness(thickness)?;
        Ok(self)
    }

    pub fn rayleigh(&self) -> Vector3 {
        self.rayleigh
    }

    pub fn set_rayleigh(&mut self, rayleigh: Vector3) -> Result<(), InvalidAtmosphere> {
        self.replace(Self {
            rayleigh,
            ..self.clone()
        })
    }

    pub fn with_rayleigh(mut self, rayleigh: Vector3) -> Result<Self, InvalidAtmosphere> {
        self.set_rayleigh(rayleigh)?;
        Ok(self)
    }

    pub fn mie(&self) -> Vector3 {
        self.mie
    }

    pub fn set_mie(&mut self, mie: Vector3) -> Result<(), InvalidAtmosphere> {
        self.replace(Self { mie, ..self.clone() })
    }

    pub fn with_mie(mut self, mie: Vector3) -> Result<Self, InvalidAtmosphere> {
        self.set_mie(mie)?;
        Ok(self)
    }

    pub fn ozone(&self) -> Vector3 {
        self.ozone
    }

    pub fn set_ozone(&mut self, ozone: Vector3) -> Result<(), InvalidAtmosphere> {
        self.replace(Self { ozone, ..self.clone() })
    }

    pub fn with_ozone(mut self, ozone: Vector3) -> Result<Self, InvalidAtmosphere> {
        self.set_ozone(ozone)?;
        Ok(self)
    }

    pub fn haze(&self) -> f32 {
        self.haze
    }

    pub fn set_haze(&mut self, haze: f32) -> Result<(), InvalidAtmosphere> {
        self.replace(Self { haze, ..self.clone() })
    }

    pub fn with_haze(mut self, haze: f32) -> Result<Self, InvalidAtmosphere> {
        self.set_haze(haze)?;
        Ok(self)
    }

    pub fn ground_albedo(&self) -> Vector3 {
        self.ground_albedo
    }

    pub fn set_ground_albedo(&mut self, ground_albedo: Vector3) -> Result<(), InvalidAtmosphere> {
        self.replace(Self {
            ground_albedo,
            ..self.clone()
        })
    }

    pub fn with_ground_albedo(mut self, ground_albedo: Vector3) -> Result<Self, InvalidAtmosphere> {
        self.set_ground_albedo(ground_albedo)?;
        Ok(self)
    }

    /// Take `next` when every field of it is accepted, else change nothing.
    fn replace(&mut self, next: Self) -> Result<(), InvalidAtmosphere> {
        next.validate()?;
        *self = next;
        Ok(())
    }

    /// Check every field against what the medium accepts.
    pub(crate) fn validate(&self) -> Result<(), InvalidAtmosphere> {
        let fail = |field, requirement| Err(InvalidAtmosphere { field, requirement });
        if !self.sea_level.is_finite() {
            return fail("sea_level", "finite");
        }
        for (field, value) in [("planet_radius", self.planet_radius), ("thickness", self.thickness)] {
            if !value.is_finite() || value <= 0.0 {
                return fail(field, "finite and greater than zero");
            }
        }
        let top_radius = self.planet_radius + self.thickness;
        if top_radius <= self.planet_radius || !(top_radius * top_radius).is_finite() {
            return fail("thickness", "representable above the surface with finite ray geometry");
        }
        for (field, value) in [("rayleigh", self.rayleigh), ("mie", self.mie), ("ozone", self.ozone)] {
            if !value.is_finite() || value.to_glam().min_element() < 0.0 {
                return fail(field, "finite and non-negative");
            }
        }
        if !self.haze.is_finite() || self.haze < 0.0 {
            return fail("haze", "finite and non-negative");
        }
        let aerosols = self.mie * self.haze;
        let extinction = self.rayleigh + aerosols + aerosols * MIE_ABSORPTION_PER_SCATTERING + self.ozone;
        if !extinction.is_finite() {
            return fail("haze", "small enough to keep the derived extinction finite");
        }
        if !self.ground_albedo.is_finite()
            || self.ground_albedo.to_glam().min_element() < 0.0
            || self.ground_albedo.to_glam().max_element() > 1.0
        {
            return fail("ground_albedo", "finite and in [0, 1]");
        }
        Ok(())
    }

    /// The participating medium this atmosphere describes. The profile
    /// shapes the authored fields leave out (scale heights, the ozone layer,
    /// the aerosols' anisotropy) are Earth's.
    pub fn medium(&self) -> AtmosphereMedium {
        let earth = AtmosphereMedium::EARTH;
        let aerosols = self.mie * self.haze;
        AtmosphereMedium {
            bottom_radius: self.planet_radius,
            top_radius: self.planet_radius + self.thickness,
            rayleigh_scattering: self.rayleigh,
            mie_scattering: aerosols,
            mie_absorption: aerosols * MIE_ABSORPTION_PER_SCATTERING,
            ozone_absorption: self.ozone,
            ground_albedo: self.ground_albedo,
            ..earth
        }
    }

    /// Altitude in km above the planet's surface of a point at world height
    /// `world_y` m.
    pub fn altitude(&self, world_y: f32) -> f32 {
        ((f64::from(world_y) - f64::from(self.sea_level)) * 1.0e-3) as f32
    }
}

/// The serialized form, defaulting each missing field to Earth's and
/// validated on the way in, so a scene cannot load an atmosphere the medium
/// rejects.
#[derive(Deserialize)]
#[serde(default)]
pub struct AtmosphereFields {
    pub sea_level: f32,
    pub planet_radius: f32,
    pub thickness: f32,
    pub rayleigh: Vector3,
    pub mie: Vector3,
    pub ozone: Vector3,
    pub haze: f32,
    pub ground_albedo: Vector3,
}

impl Default for AtmosphereFields {
    fn default() -> Self {
        let Atmosphere {
            sea_level,
            planet_radius,
            thickness,
            rayleigh,
            mie,
            ozone,
            haze,
            ground_albedo,
        } = Atmosphere::default();
        Self {
            sea_level,
            planet_radius,
            thickness,
            rayleigh,
            mie,
            ozone,
            haze,
            ground_albedo,
        }
    }
}

impl TryFrom<AtmosphereFields> for Atmosphere {
    type Error = InvalidAtmosphere;

    fn try_from(fields: AtmosphereFields) -> Result<Self, Self::Error> {
        let atmosphere = Self {
            sea_level: fields.sea_level,
            planet_radius: fields.planet_radius,
            thickness: fields.thickness,
            rayleigh: fields.rayleigh,
            mie: fields.mie,
            ozone: fields.ozone,
            haze: fields.haze,
            ground_albedo: fields.ground_albedo,
        };
        atmosphere.validate()?;
        Ok(atmosphere)
    }
}

#[cfg(test)]
#[path = "tests/atmosphere_component/mod.rs"]
mod tests;
