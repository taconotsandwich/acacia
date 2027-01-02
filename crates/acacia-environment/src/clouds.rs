use acacia_core::{AssetId, AssetRef, Vector2};
use acacia_ecs::Component;
use acacia_image::Texture;
use serde::{Deserialize, Serialize};

/// A layer of procedural volumetric clouds, authored independently of its
/// renderer quality. Coverage and cloud type may be modulated by a weather
/// texture (red: coverage, green: type); an unset map means uniform weather.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
#[component(name = "VolumetricClouds", enableable)]
#[serde(try_from = "CloudFields")]
pub struct VolumetricClouds {
    /// Bottom of the layer above sea level, in metres.
    pub(crate) bottom_altitude: f32,
    /// Vertical extent of the layer, in metres.
    pub(crate) thickness: f32,
    /// Covered fraction, from clear (zero) to overcast (one).
    pub(crate) coverage: f32,
    /// Shape from stratus (zero) to cumulus (one).
    pub(crate) cloud_type: f32,
    /// Extinction coefficient at unit density, per metre.
    pub(crate) extinction: f32,
    /// Fraction of extinguished light scattered, in [0, 1].
    pub(crate) scattering_albedo: f32,
    /// Horizontal velocity along world X and Z, in metres per second.
    pub(crate) wind: Vector2,
    /// Optional weather texture asset, with coverage and type in RG.
    pub(crate) weather_map: AssetId,
    /// Whether this layer attenuates the sun's light on the scene.
    pub(crate) casts_shadows: bool,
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
            wind: Vector2::ZERO,
            weather_map: AssetId::NIL,
            casts_shadows: true,
        }
    }
}

/// A cloud field outside its physical or finite range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("VolumetricClouds {field} must be {requirement}")]
#[non_exhaustive]
pub struct InvalidVolumetricClouds {
    pub field: &'static str,
    pub requirement: &'static str,
}

impl VolumetricClouds {
    pub fn bottom_altitude(&self) -> f32 {
        self.bottom_altitude
    }

    pub fn set_bottom_altitude(&mut self, bottom_altitude: f32) -> Result<(), InvalidVolumetricClouds> {
        self.replace(Self {
            bottom_altitude,
            ..self.clone()
        })
    }

    pub fn with_bottom_altitude(mut self, bottom_altitude: f32) -> Result<Self, InvalidVolumetricClouds> {
        self.set_bottom_altitude(bottom_altitude)?;
        Ok(self)
    }

    pub fn thickness(&self) -> f32 {
        self.thickness
    }

    pub fn set_thickness(&mut self, thickness: f32) -> Result<(), InvalidVolumetricClouds> {
        self.replace(Self {
            thickness,
            ..self.clone()
        })
    }

    pub fn with_thickness(mut self, thickness: f32) -> Result<Self, InvalidVolumetricClouds> {
        self.set_thickness(thickness)?;
        Ok(self)
    }

    pub fn coverage(&self) -> f32 {
        self.coverage
    }

    pub fn set_coverage(&mut self, coverage: f32) -> Result<(), InvalidVolumetricClouds> {
        self.replace(Self {
            coverage,
            ..self.clone()
        })
    }

    pub fn with_coverage(mut self, coverage: f32) -> Result<Self, InvalidVolumetricClouds> {
        self.set_coverage(coverage)?;
        Ok(self)
    }

    pub fn cloud_type(&self) -> f32 {
        self.cloud_type
    }

    pub fn set_cloud_type(&mut self, cloud_type: f32) -> Result<(), InvalidVolumetricClouds> {
        self.replace(Self {
            cloud_type,
            ..self.clone()
        })
    }

    pub fn with_cloud_type(mut self, cloud_type: f32) -> Result<Self, InvalidVolumetricClouds> {
        self.set_cloud_type(cloud_type)?;
        Ok(self)
    }

    pub fn extinction(&self) -> f32 {
        self.extinction
    }

    pub fn set_extinction(&mut self, extinction: f32) -> Result<(), InvalidVolumetricClouds> {
        self.replace(Self {
            extinction,
            ..self.clone()
        })
    }

    pub fn with_extinction(mut self, extinction: f32) -> Result<Self, InvalidVolumetricClouds> {
        self.set_extinction(extinction)?;
        Ok(self)
    }

    pub fn scattering_albedo(&self) -> f32 {
        self.scattering_albedo
    }

    pub fn set_scattering_albedo(&mut self, scattering_albedo: f32) -> Result<(), InvalidVolumetricClouds> {
        self.replace(Self {
            scattering_albedo,
            ..self.clone()
        })
    }

    pub fn with_scattering_albedo(mut self, scattering_albedo: f32) -> Result<Self, InvalidVolumetricClouds> {
        self.set_scattering_albedo(scattering_albedo)?;
        Ok(self)
    }

    pub fn wind(&self) -> Vector2 {
        self.wind
    }

    pub fn set_wind(&mut self, wind: Vector2) -> Result<(), InvalidVolumetricClouds> {
        self.replace(Self { wind, ..self.clone() })
    }

    pub fn with_wind(mut self, wind: Vector2) -> Result<Self, InvalidVolumetricClouds> {
        self.set_wind(wind)?;
        Ok(self)
    }

    pub fn weather_map(&self) -> AssetRef<Texture> {
        AssetRef::new(self.weather_map)
    }

    pub fn set_weather_map(&mut self, weather_map: AssetRef<Texture>) {
        self.weather_map = weather_map.id();
    }

    #[must_use]
    pub fn with_weather_map(mut self, weather_map: AssetRef<Texture>) -> Self {
        self.weather_map = weather_map.id();
        self
    }

    pub fn casts_shadows(&self) -> bool {
        self.casts_shadows
    }

    pub fn set_casts_shadows(&mut self, casts_shadows: bool) {
        self.casts_shadows = casts_shadows;
    }

    #[must_use]
    pub fn with_casts_shadows(mut self, casts_shadows: bool) -> Self {
        self.casts_shadows = casts_shadows;
        self
    }

    /// Take `next` when every field of it is accepted, else change nothing.
    fn replace(&mut self, next: Self) -> Result<(), InvalidVolumetricClouds> {
        next.validate()?;
        *self = next;
        Ok(())
    }

    /// Validate the authored values before loading or writing the layer.
    pub(crate) fn validate(&self) -> Result<(), InvalidVolumetricClouds> {
        let fail = |field, requirement| Err(InvalidVolumetricClouds { field, requirement });
        if !self.bottom_altitude.is_finite() {
            return fail("bottom_altitude", "finite");
        }
        if !self.thickness.is_finite() || self.thickness <= 0.0 {
            return fail("thickness", "finite and positive");
        }
        let top = self.bottom_altitude + self.thickness;
        if !top.is_finite() || top <= self.bottom_altitude {
            return fail("thickness", "large enough to form a finite layer above its bottom");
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

/// Every field of a [`VolumetricClouds`] layer, checked together when it becomes
/// one: the layer's bottom and thickness are valid only as a pair.
#[derive(Deserialize)]
#[serde(default)]
pub struct CloudFields {
    pub bottom_altitude: f32,
    pub thickness: f32,
    pub coverage: f32,
    pub cloud_type: f32,
    pub extinction: f32,
    pub scattering_albedo: f32,
    pub wind: Vector2,
    pub weather_map: AssetId,
    pub casts_shadows: bool,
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
            casts_shadows: clouds.casts_shadows,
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
            casts_shadows: fields.casts_shadows,
        };
        clouds.validate()?;
        Ok(clouds)
    }
}
