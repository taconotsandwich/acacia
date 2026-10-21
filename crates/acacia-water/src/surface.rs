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

impl WaterKind {
    /// The kind's index on the scripting surface.
    pub fn index(self) -> u32 {
        match self {
            Self::Ocean => 0,
            Self::Lake => 1,
        }
    }

    /// The kind at `index` on the scripting surface.
    pub fn from_index(index: u32) -> Option<Self> {
        match index {
            0 => Some(Self::Ocean),
            1 => Some(Self::Lake),
            _ => None,
        }
    }
}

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
    pub kind: WaterKind,
    /// Wind speed ten metres above the water, m/s.
    pub wind_speed: f32,
    /// Direction the wind blows towards, in degrees from world +X towards
    /// world +Z.
    pub wind_direction: f32,
    /// Distance the wind has blown over open water, m. Longer fetches raise
    /// longer, higher waves; a lake's waves never see more than its longest
    /// side.
    pub fetch: f32,
    /// How far the waves pull the water towards their crests, sharpening
    /// them: 0 is rounded, 1 the full sideways motion of the water.
    pub choppiness: f32,
    /// The draw of the random phases the waves start from.
    pub seed: u32,
    /// Light the water absorbs, per m, for the red, green and blue
    /// primaries. The defaults are clear water's.
    pub absorption: Vec3,
    /// Light the water scatters, per m, for the red, green and blue
    /// primaries. The defaults are clear water's.
    pub scattering: Vec3,
    /// Size of a lake along world X and Z, m. An ocean ignores it.
    pub footprint: Vec2,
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
        write!(
            f,
            "WaterSurface {} must be {}",
            self.field, self.requirement
        )
    }
}

impl std::error::Error for InvalidWaterSurface {}

impl WaterSurface {
    /// Check every field against what the waves accept.
    pub fn validate(&self) -> Result<(), InvalidWaterSurface> {
        let fail = |field, requirement| Err(InvalidWaterSurface { field, requirement });
        for (field, value) in [
            ("wind_speed", self.wind_speed),
            ("choppiness", self.choppiness),
        ] {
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
        for (field, value) in [
            ("absorption", self.absorption),
            ("scattering", self.scattering),
        ] {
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
    pub fn wind_vector(&self) -> Vec2 {
        Vec2::from_angle(self.wind_direction.to_radians())
    }

    /// Distance the wind blows over this water, m: the authored fetch, cut
    /// to a lake's longest side.
    pub fn effective_fetch(&self) -> f32 {
        match self.kind {
            WaterKind::Ocean => self.fetch,
            WaterKind::Lake => self.fetch.min(self.footprint.max_element()),
        }
    }

    /// The wave spectrum the wind raises on this water.
    pub fn spectrum(&self) -> WaveSpectrum {
        WaveSpectrum::new(self.wind_speed, self.wind_vector(), self.effective_fetch())
    }

    /// Whether the water covers the point `offset` `(x, z)` m from the
    /// surface's origin.
    pub fn covers(&self, offset: Vec2) -> bool {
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
    pub fn raises_the_same_waves_as(&self, other: &Self) -> bool {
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
        surface.validate()?;
        Ok(surface)
    }
}

#[cfg(test)]
#[path = "tests/surface/mod.rs"]
mod tests;
