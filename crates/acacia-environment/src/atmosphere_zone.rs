use acacia_core::{SettingOverride, Vector3};
#[cfg(feature = "runtime-render")]
use glam::Vec3;

use crate::Atmosphere;

// This is the native schema of the existing ZoneProfile asset, consumed by
// both Rust and managed Zone3D profile references.
#[derive(Clone, Debug, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(
    type_name = "acacia.environment.Atmosphere",
    resolve_mode = Ordered,
    conflicts = AtmosphereOverride::conflicting_fields
)]
#[non_exhaustive]
pub struct AtmosphereOverride {
    #[zone_field(blend = Step)]
    pub enabled: SettingOverride<bool>,
    #[zone_field(blend = Lerp, units = "m")]
    pub sea_level: SettingOverride<f32>,
    #[zone_field(
        blend = Lerp,
        units = "km",
        range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) }
    )]
    pub planet_radius: SettingOverride<f32>,
    #[zone_field(
        blend = Lerp,
        units = "km",
        range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) }
    )]
    pub thickness: SettingOverride<f32>,
    #[zone_field(
        blend = Lerp,
        units = "1/km",
        range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) }
    )]
    pub rayleigh: SettingOverride<Vector3>,
    #[zone_field(
        blend = Lerp,
        units = "1/km",
        range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) }
    )]
    pub mie: SettingOverride<Vector3>,
    #[zone_field(
        blend = Lerp,
        units = "1/km",
        range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) }
    )]
    pub ozone: SettingOverride<Vector3>,
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) })]
    pub haze: SettingOverride<f32>,
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(0.0), max: Some(1.0) })]
    pub ground_albedo: SettingOverride<Vector3>,
}

impl AtmosphereOverride {
    #[expect(
        clippy::too_many_arguments,
        reason = "matches the approved plain-field inherit constructor in both languages"
    )]
    pub fn inherit(
        enabled: bool,
        sea_level: f32,
        planet_radius: f32,
        thickness: f32,
        rayleigh: Vector3,
        mie: Vector3,
        ozone: Vector3,
        haze: f32,
        ground_albedo: Vector3,
    ) -> Self {
        Self {
            enabled: SettingOverride::inherit(enabled),
            sea_level: SettingOverride::inherit(sea_level),
            planet_radius: SettingOverride::inherit(planet_radius),
            thickness: SettingOverride::inherit(thickness),
            rayleigh: SettingOverride::inherit(rayleigh),
            mie: SettingOverride::inherit(mie),
            ozone: SettingOverride::inherit(ozone),
            haze: SettingOverride::inherit(haze),
            ground_albedo: SettingOverride::inherit(ground_albedo),
        }
    }

    fn from_base(scene: &Atmosphere) -> Self {
        Self::inherit(
            true,
            scene.sea_level,
            scene.planet_radius,
            scene.thickness,
            scene.rayleigh,
            scene.mie,
            scene.ozone,
            scene.haze,
            scene.ground_albedo,
        )
    }

    /// This override with `enabled` set.
    #[must_use]
    pub fn with_enabled(mut self, enabled: SettingOverride<bool>) -> Self {
        self.enabled = enabled;
        self
    }

    /// This override with `sea_level` set.
    #[must_use]
    pub fn with_sea_level(mut self, sea_level: SettingOverride<f32>) -> Self {
        self.sea_level = sea_level;
        self
    }

    /// This override with `planet_radius` set.
    #[must_use]
    pub fn with_planet_radius(mut self, planet_radius: SettingOverride<f32>) -> Self {
        self.planet_radius = planet_radius;
        self
    }

    /// This override with `thickness` set.
    #[must_use]
    pub fn with_thickness(mut self, thickness: SettingOverride<f32>) -> Self {
        self.thickness = thickness;
        self
    }

    /// This override with `rayleigh` set.
    #[must_use]
    pub fn with_rayleigh(mut self, rayleigh: SettingOverride<Vector3>) -> Self {
        self.rayleigh = rayleigh;
        self
    }

    /// This override with `mie` set.
    #[must_use]
    pub fn with_mie(mut self, mie: SettingOverride<Vector3>) -> Self {
        self.mie = mie;
        self
    }

    /// This override with `ozone` set.
    #[must_use]
    pub fn with_ozone(mut self, ozone: SettingOverride<Vector3>) -> Self {
        self.ozone = ozone;
        self
    }

    /// This override with `haze` set.
    #[must_use]
    pub fn with_haze(mut self, haze: SettingOverride<f32>) -> Self {
        self.haze = haze;
        self
    }

    /// This override with `ground_albedo` set.
    #[must_use]
    pub fn with_ground_albedo(mut self, ground_albedo: SettingOverride<Vector3>) -> Self {
        self.ground_albedo = ground_albedo;
        self
    }
}

impl Default for AtmosphereOverride {
    fn default() -> Self {
        Self::from_base(&Atmosphere::default())
    }
}

impl AtmosphereOverride {
    /// The atmosphere this override's values describe, whatever `enabled` says.
    fn atmosphere(&self) -> Atmosphere {
        Atmosphere {
            sea_level: self.sea_level.value,
            planet_radius: self.planet_radius.value,
            thickness: self.thickness.value,
            rayleigh: self.rayleigh.value,
            mie: self.mie.value,
            ozone: self.ozone.value,
            haze: self.haze.value,
            ground_albedo: self.ground_albedo.value,
        }
    }

    fn conflicting_fields(&self) -> &'static [&'static str] {
        if self.planet_radius.value <= 0.0 {
            return &["planet_radius"];
        }
        if self.thickness.value <= 0.0 {
            return &["thickness"];
        }
        match self.atmosphere().validate() {
            Ok(()) => &[],
            Err(error) if error.field == "thickness" => &["planet_radius", "thickness"],
            Err(_) => &["rayleigh", "mie", "ozone", "haze"],
        }
    }

    #[cfg(feature = "runtime-render")]
    fn apply(&self) -> Option<Atmosphere> {
        self.enabled.value.then(|| self.atmosphere())
    }
}

#[cfg(feature = "runtime-render")]
pub(crate) fn at_point(world: &acacia_ecs::World, base: &Atmosphere, point: Vec3, layers: u32) -> Option<Atmosphere> {
    let base_override = AtmosphereOverride::from_base(base);
    match acacia_zone::engine::query_zones_3d(world, point, acacia_zone::ZoneLayerMask::new(layers)).and_then(|query| {
        acacia_zone::engine::zone_query_resolve_override(&acacia_zone::ZoneQuery::Query3D(query), base_override)
    }) {
        Ok(resolved) => resolved.apply(),
        Err(error) => {
            tracing::warn!("atmosphere point zone evaluation failed: {error}");
            Some(base.clone())
        }
    }
}

#[cfg(feature = "runtime-render")]
pub(crate) fn for_query(base: &Atmosphere, zones: Option<&acacia_render::CurrentRenderZones>) -> Option<Atmosphere> {
    let Some(zones) = zones else {
        return Some(base.clone());
    };
    let base_override = AtmosphereOverride::from_base(base);
    match acacia_zone::engine::zone_query_resolve_override(&zones.query, base_override) {
        Ok(resolved) => resolved.apply(),
        Err(error) => {
            tracing::warn!("atmosphere zone evaluation failed: {error}");
            Some(base.clone())
        }
    }
}

#[cfg(feature = "runtime-render")]
pub(crate) fn for_view(world: &acacia_ecs::World, base: &Atmosphere) -> Option<Atmosphere> {
    let zones = acacia_render::CurrentRenderZones::current(world);
    for_query(base, zones.as_deref())
}

#[cfg(all(test, feature = "runtime-render"))]
#[path = "tests/atmosphere_zone.rs"]
mod tests;
