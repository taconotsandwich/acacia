use std::fmt;

use acacia_core::AssetId;
use acacia_ecs::Component;
use glam::Vec2;
use serde::{Deserialize, Serialize};

/// A layer of procedural volumetric clouds, authored independently of its
/// renderer quality. Coverage and cloud type may be modulated by a weather
/// texture (red: coverage, green: type); an unset map means uniform weather.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
#[component(name = "VolumetricClouds", enableable)]
#[serde(try_from = "CloudFields")]
pub struct VolumetricClouds {
    /// Bottom of the layer above sea level, in metres.
    pub bottom_altitude: f32,
    /// Vertical extent of the layer, in metres.
    pub thickness: f32,
    /// Covered fraction, from clear (zero) to overcast (one).
    pub coverage: f32,
    /// Shape from stratus (zero) to cumulus (one).
    pub cloud_type: f32,
    /// Extinction coefficient at unit density, per metre.
    pub extinction: f32,
    /// Fraction of extinguished light scattered, in [0, 1].
    pub scattering_albedo: f32,
    /// Horizontal velocity along world X and Z, in metres per second.
    pub wind: Vec2,
    /// Optional weather texture asset, with coverage and type in RG.
    pub weather_map: AssetId,
    /// Whether this layer attenuates the sun's light on the scene.
    pub cast_shadows: bool,
}

impl Default for VolumetricClouds {
    fn default() -> Self {
        Self {
            bottom_altitude: 1500.0,
            thickness: 2000.0,
            coverage: 0.5,
            cloud_type: 0.5,
            extinction: 0.01,
            scattering_albedo: 0.9,
            wind: Vec2::ZERO,
            weather_map: AssetId::NIL,
            cast_shadows: true,
        }
    }
}

/// A cloud field outside its physical or finite range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidVolumetricClouds {
    pub field: &'static str,
    pub requirement: &'static str,
}

impl fmt::Display for InvalidVolumetricClouds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "VolumetricClouds {} must be {}",
            self.field, self.requirement
        )
    }
}

impl std::error::Error for InvalidVolumetricClouds {}

impl VolumetricClouds {
    /// Validate the authored values before loading or writing the layer.
    pub fn validate(&self) -> Result<(), InvalidVolumetricClouds> {
        let fail = |field, requirement| Err(InvalidVolumetricClouds { field, requirement });
        if !self.bottom_altitude.is_finite() {
            return fail("bottom_altitude", "finite");
        }
        if !self.thickness.is_finite() || self.thickness <= 0.0 {
            return fail("thickness", "finite and positive");
        }
        let top = self.bottom_altitude + self.thickness;
        if !top.is_finite() || top <= self.bottom_altitude {
            return fail(
                "thickness",
                "large enough to form a finite layer above its bottom",
            );
        }
        for (field, value) in [
            ("coverage", self.coverage),
            ("cloud_type", self.cloud_type),
            ("scattering_albedo", self.scattering_albedo),
        ] {
            if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                return fail(field, "in [0, 1]");
            }
        }
        if !self.extinction.is_finite() || self.extinction < 0.0 {
            return fail("extinction", "finite and non-negative");
        }
        if !self.wind.is_finite() {
            return fail("wind", "finite");
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(default)]
struct CloudFields {
    bottom_altitude: f32,
    thickness: f32,
    coverage: f32,
    cloud_type: f32,
    extinction: f32,
    scattering_albedo: f32,
    wind: Vec2,
    weather_map: AssetId,
    cast_shadows: bool,
}

impl Default for CloudFields {
    fn default() -> Self {
        let clouds = VolumetricClouds::default();
        Self {
            bottom_altitude: clouds.bottom_altitude,
            thickness: clouds.thickness,
            coverage: clouds.coverage,
            cloud_type: clouds.cloud_type,
            extinction: clouds.extinction,
            scattering_albedo: clouds.scattering_albedo,
            wind: clouds.wind,
            weather_map: clouds.weather_map,
            cast_shadows: clouds.cast_shadows,
        }
    }
}

impl TryFrom<CloudFields> for VolumetricClouds {
    type Error = InvalidVolumetricClouds;

    fn try_from(fields: CloudFields) -> Result<Self, Self::Error> {
        let clouds = Self {
            bottom_altitude: fields.bottom_altitude,
            thickness: fields.thickness,
            coverage: fields.coverage,
            cloud_type: fields.cloud_type,
            extinction: fields.extinction,
            scattering_albedo: fields.scattering_albedo,
            wind: fields.wind,
            weather_map: fields.weather_map,
            cast_shadows: fields.cast_shadows,
        };
        clouds.validate()?;
        Ok(clouds)
    }
}
