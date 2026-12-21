//! The authored water surface of a scene.

use std::fmt;

use acacia_ecs::Component;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::WaveSpectrum;

/// What body of water a [`WaterSurface`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaterKind {
    /// Open water that covers the whole horizontal plane.
    #[default]
    Ocean,
    /// Enclosed water that covers only its
    /// [`footprint`](WaterSurface::footprint), and whose waves the wind can
    /// raise only across it.
    Lake,
}

impl WaterKind {}

/// A body of water whose waves the wind raises.
///
/// The surface rests level at the entity's world height and its waves are
/// laid out from the entity's position; the entity's rotation and scale do
/// not apply, and a lake's footprint is centred on it along world X and Z.
///
/// The waves follow from the wind and the distance it blows over the water,
/// drawn from [`seed`](Self::seed), so the same surface raises the same sea
/// on every machine. Distances are metres and speeds metres per second.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
#[component(name = "WaterSurface", enableable)]
#[serde(try_from = "WaterSurfaceFields")]
pub struct WaterSurface {
    /// Whether the water is open or enclosed.
    pub(crate) kind: WaterKind,
    /// Wind speed ten metres above the water, m/s.
    pub(crate) wind_speed: f32,
    /// Direction the wind blows towards, in degrees from world +X towards
    /// world +Z.
    pub(crate) wind_direction: f32,
    /// Distance the wind has blown over open water, m. Longer fetches raise
    /// longer, higher waves; a lake's waves never see more than its longest
    /// side.
    pub(crate) fetch: f32,
    /// How far the waves pull the water towards their crests, sharpening
    /// them: 0 is rounded, 1 the full sideways motion of the water.
    pub(crate) choppiness: f32,
    /// The draw of the random phases the waves start from.
    pub(crate) seed: u32,
    /// Light the water absorbs, per m, for the red, green and blue
    /// primaries. The defaults are clear water's.
    pub(crate) absorption: Vec3,
    /// Light the water scatters, per m, for the red, green and blue
    /// primaries. The defaults are clear water's.
    pub(crate) scattering: Vec3,
    /// Size of a lake along world X and Z, m. An ocean ignores it.
    pub(crate) footprint: Vec2,
}

impl Default for WaterSurface {
    fn default() -> Self {
        Self {
            kind: WaterKind::Ocean,
            wind_speed: 8.0,
            wind_direction: 0.0,
            fetch: 100_000.0,
            choppiness: 1.0,
            seed: 0,
            // Pure water at 650, 550 and 450 nm: absorption after Pope and
            // Fry, scattering after Morel.
            absorption: Vec3::new(0.340, 0.0565, 0.00922),
            scattering: Vec3::new(0.0009, 0.0019, 0.0045),
            footprint: Vec2::splat(100.0),
        }
    }
}

/// A [`WaterSurface`] field outside the values the waves accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidWaterSurface {
    /// The offending field.
    pub field: &'static str,
    /// What the field must be.
    pub requirement: &'static str,
}

impl fmt::Display for InvalidWaterSurface {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WaterSurface {} must be {}", self.field, self.requirement)
    }
}

impl std::error::Error for InvalidWaterSurface {}

impl WaterSurface {
    pub fn kind(&self) -> WaterKind {
        self.kind
    }

    pub fn set_kind(&mut self, kind: WaterKind) {
        self.kind = kind;
    }

    pub fn with_kind(mut self, kind: WaterKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn wind_speed(&self) -> f32 {
        self.wind_speed
    }

    pub fn set_wind_speed(&mut self, wind_speed: f32) -> Result<(), InvalidWaterSurface> {
        if !wind_speed.is_finite() || wind_speed < 0.0 {
            return Err(InvalidWaterSurface {
                field: "wind_speed",
                requirement: "finite and non-negative",
            });
        }
        self.wind_speed = wind_speed;
        Ok(())
    }

    pub fn with_wind_speed(mut self, wind_speed: f32) -> Result<Self, InvalidWaterSurface> {
        self.set_wind_speed(wind_speed)?;
        Ok(self)
    }

    pub fn wind_direction(&self) -> f32 {
        self.wind_direction
    }

    pub fn set_wind_direction(&mut self, wind_direction: f32) -> Result<(), InvalidWaterSurface> {
        if !wind_direction.is_finite() {
            return Err(InvalidWaterSurface {
                field: "wind_direction",
                requirement: "finite",
            });
        }
        self.wind_direction = wind_direction;
        Ok(())
    }

    pub fn with_wind_direction(mut self, wind_direction: f32) -> Result<Self, InvalidWaterSurface> {
        self.set_wind_direction(wind_direction)?;
        Ok(self)
    }

    pub fn fetch(&self) -> f32 {
        self.fetch
    }

    pub fn set_fetch(&mut self, fetch: f32) -> Result<(), InvalidWaterSurface> {
        if !fetch.is_finite() || fetch <= 0.0 {
            return Err(InvalidWaterSurface {
                field: "fetch",
                requirement: "finite and greater than zero",
            });
        }
        self.fetch = fetch;
        Ok(())
    }

    pub fn with_fetch(mut self, fetch: f32) -> Result<Self, InvalidWaterSurface> {
        self.set_fetch(fetch)?;
        Ok(self)
    }

    pub fn choppiness(&self) -> f32 {
        self.choppiness
    }

    pub fn set_choppiness(&mut self, choppiness: f32) -> Result<(), InvalidWaterSurface> {
        if !choppiness.is_finite() || choppiness < 0.0 {
            return Err(InvalidWaterSurface {
                field: "choppiness",
                requirement: "finite and non-negative",
            });
        }
        self.choppiness = choppiness;
        Ok(())
    }

    pub fn with_choppiness(mut self, choppiness: f32) -> Result<Self, InvalidWaterSurface> {
        self.set_choppiness(choppiness)?;
        Ok(self)
    }

    pub fn seed(&self) -> u32 {
        self.seed
    }

    pub fn set_seed(&mut self, seed: u32) {
        self.seed = seed;
    }

    pub fn with_seed(mut self, seed: u32) -> Self {
        self.seed = seed;
        self
    }

    pub fn absorption(&self) -> Vec3 {
        self.absorption
    }

    pub fn set_absorption(&mut self, absorption: Vec3) -> Result<(), InvalidWaterSurface> {
        if !absorption.is_finite() || absorption.min_element() < 0.0 {
            return Err(InvalidWaterSurface {
                field: "absorption",
                requirement: "finite and non-negative",
            });
        }
        self.absorption = absorption;
        Ok(())
    }

    pub fn with_absorption(mut self, absorption: Vec3) -> Result<Self, InvalidWaterSurface> {
        self.set_absorption(absorption)?;
        Ok(self)
    }

    pub fn scattering(&self) -> Vec3 {
        self.scattering
    }

    pub fn set_scattering(&mut self, scattering: Vec3) -> Result<(), InvalidWaterSurface> {
        if !scattering.is_finite() || scattering.min_element() < 0.0 {
            return Err(InvalidWaterSurface {
                field: "scattering",
                requirement: "finite and non-negative",
            });
        }
        self.scattering = scattering;
        Ok(())
    }

    pub fn with_scattering(mut self, scattering: Vec3) -> Result<Self, InvalidWaterSurface> {
        self.set_scattering(scattering)?;
        Ok(self)
    }

    pub fn footprint(&self) -> Vec2 {
        self.footprint
    }

    pub fn set_footprint(&mut self, footprint: Vec2) -> Result<(), InvalidWaterSurface> {
        if !footprint.is_finite() || footprint.min_element() <= 0.0 {
            return Err(InvalidWaterSurface {
                field: "footprint",
                requirement: "finite and greater than zero",
            });
        }
        self.footprint = footprint;
        Ok(())
    }

    pub fn with_footprint(mut self, footprint: Vec2) -> Result<Self, InvalidWaterSurface> {
        self.set_footprint(footprint)?;
        Ok(self)
    }

    /// Check every field against what the waves accept.
    pub(crate) fn validate_fields(&self) -> Result<(), InvalidWaterSurface> {
        let fail = |field, requirement| Err(InvalidWaterSurface { field, requirement });
        for (field, value) in [("wind_speed", self.wind_speed), ("choppiness", self.choppiness)] {
            if !value.is_finite() || value < 0.0 {
                return fail(field, "finite and non-negative");
            }
        }
        if !self.wind_direction.is_finite() {
            return fail("wind_direction", "finite");
        }
        if !self.fetch.is_finite() || self.fetch <= 0.0 {
            return fail("fetch", "finite and greater than zero");
        }
        for (field, value) in [("absorption", self.absorption), ("scattering", self.scattering)] {
            if !value.is_finite() || value.min_element() < 0.0 {
                return fail(field, "finite and non-negative");
            }
        }
        if !self.footprint.is_finite() || self.footprint.min_element() <= 0.0 {
            return fail("footprint", "finite and greater than zero");
        }
        Ok(())
    }

    /// Unit vector `(x, z)` the wind blows towards.
    pub(crate) fn wind_vector(&self) -> Vec2 {
        Vec2::from_angle(self.wind_direction.to_radians())
    }

    /// Distance the wind blows over this water, m: the authored fetch, cut
    /// to a lake's longest side.
    pub(crate) fn effective_fetch(&self) -> f32 {
        match self.kind {
            WaterKind::Ocean => self.fetch,
            WaterKind::Lake => self.fetch.min(self.footprint.max_element()),
        }
    }

    /// The wave spectrum the wind raises on this water.
    pub(crate) fn wave_spectrum(&self) -> WaveSpectrum {
        WaveSpectrum::new(self.wind_speed, self.wind_vector(), self.effective_fetch())
    }

    /// Whether the water covers the point `offset` `(x, z)` m from the
    /// surface's origin.
    pub(crate) fn covers(&self, offset: Vec2) -> bool {
        match self.kind {
            WaterKind::Ocean => true,
            WaterKind::Lake => {
                let half = self.footprint * 0.5;
                offset.x.abs() <= half.x && offset.y.abs() <= half.y
            }
        }
    }

    /// Whether `other` raises the same waves, so a surface edited only in
    /// its optics or its lake's size can keep its evaluated waves.
    pub(crate) fn raises_the_same_waves_as(&self, other: &Self) -> bool {
        self.wind_speed == other.wind_speed
            && self.wind_direction == other.wind_direction
            && self.effective_fetch() == other.effective_fetch()
            && self.choppiness == other.choppiness
            && self.seed == other.seed
    }
}

/// The serialized form, defaulting each missing field and validated on the
/// way in, so a scene cannot load a surface the waves reject.
#[derive(Deserialize)]
#[serde(default)]
struct WaterSurfaceFields {
    kind: WaterKind,
    wind_speed: f32,
    wind_direction: f32,
    fetch: f32,
    choppiness: f32,
    seed: u32,
    absorption: Vec3,
    scattering: Vec3,
    footprint: Vec2,
}

impl Default for WaterSurfaceFields {
    fn default() -> Self {
        let WaterSurface {
            kind,
            wind_speed,
            wind_direction,
            fetch,
            choppiness,
            seed,
            absorption,
            scattering,
            footprint,
        } = WaterSurface::default();
        Self {
            kind,
            wind_speed,
            wind_direction,
            fetch,
            choppiness,
            seed,
            absorption,
            scattering,
            footprint,
        }
    }
}

impl TryFrom<WaterSurfaceFields> for WaterSurface {
    type Error = InvalidWaterSurface;

    fn try_from(fields: WaterSurfaceFields) -> Result<Self, Self::Error> {
        let surface = Self {
            kind: fields.kind,
            wind_speed: fields.wind_speed,
            wind_direction: fields.wind_direction,
            fetch: fields.fetch,
            choppiness: fields.choppiness,
            seed: fields.seed,
            absorption: fields.absorption,
            scattering: fields.scattering,
            footprint: fields.footprint,
        };
        surface.validate_fields()?;
        Ok(surface)
    }
}

#[cfg(test)]
#[path = "tests/surface/mod.rs"]
mod tests;
