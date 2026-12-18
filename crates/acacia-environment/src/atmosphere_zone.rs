use acacia_core::SettingOverride;
use glam::Vec3;

use crate::Atmosphere;

// This is the native schema of the existing ZoneProfile asset, consumed by
// both Rust and managed Zone3D profile references.
#[derive(Clone, Debug, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.environment.Atmosphere", resolve_mode = Ordered)]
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
    pub rayleigh: SettingOverride<Vec3>,
    #[zone_field(
        blend = Lerp,
        units = "1/km",
        range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) }
    )]
    pub mie: SettingOverride<Vec3>,
    #[zone_field(
        blend = Lerp,
        units = "1/km",
        range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) }
    )]
    pub ozone: SettingOverride<Vec3>,
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) })]
    pub haze: SettingOverride<f32>,
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(0.0), max: Some(1.0) })]
    pub ground_albedo: SettingOverride<Vec3>,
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
        rayleigh: Vec3,
        mie: Vec3,
        ozone: Vec3,
        haze: f32,
        ground_albedo: Vec3,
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
}

impl Default for AtmosphereOverride {
    fn default() -> Self {
        Self::from_base(&Atmosphere::default())
    }
}

impl AtmosphereOverride {
    #[cfg(feature = "runtime-render")]
    fn apply(&self, base: &Atmosphere) -> Option<Atmosphere> {
        if !self.enabled.value {
            return None;
        }
        let resolved = Atmosphere {
            sea_level: self.sea_level.value,
            planet_radius: self.planet_radius.value,
            thickness: self.thickness.value,
            rayleigh: self.rayleigh.value,
            mie: self.mie.value,
            ozone: self.ozone.value,
            haze: self.haze.value,
            ground_albedo: self.ground_albedo.value,
        };
        Some(if resolved.validate().is_ok() {
            resolved
        } else {
            base.clone()
        })
    }
}

#[cfg(feature = "runtime-render")]
fn binding(world: &acacia_ecs::World) -> Option<acacia_zone::ZoneType<AtmosphereOverride>> {
    world
        .get_resource::<crate::zone_overrides::EnvironmentZoneBindings>()
        .map(|bindings| bindings.atmosphere.clone())
        .or_else(|| {
            world
                .get_resource::<acacia_zone::ZoneOverrideRegistry>()
                .and_then(|registry| registry.register().ok())
        })
}

#[cfg(feature = "runtime-render")]
pub(crate) fn at_point(world: &acacia_ecs::World, base: &Atmosphere, point: Vec3, layers: u32) -> Option<Atmosphere> {
    let Some(binding) = binding(world) else {
        return Some(base.clone());
    };
    let base_override = AtmosphereOverride::from_base(base);
    match acacia_zone::Zones::query_3d(world, point, acacia_zone::ZoneLayerMask::new(layers))
        .and_then(|query| query.resolve(&binding, base_override, None))
    {
        Ok(resolved) => resolved.apply(base),
        Err(error) => {
            tracing::warn!("atmosphere point zone evaluation failed: {error}");
            Some(base.clone())
        }
    }
}

#[cfg(feature = "runtime-render")]
pub(crate) fn for_query(
    world: &acacia_ecs::World,
    base: &Atmosphere,
    zones: Option<&acacia_render::CurrentRenderZones>,
) -> Option<Atmosphere> {
    let (Some(zones), Some(binding)) = (zones, binding(world)) else {
        return Some(base.clone());
    };
    let base_override = AtmosphereOverride::from_base(base);
    match zones.evaluate(&binding, base_override, None) {
        Ok(resolved) => resolved.apply(base),
        Err(error) => {
            tracing::warn!("atmosphere zone evaluation failed: {error}");
            Some(base.clone())
        }
    }
}

#[cfg(feature = "runtime-render")]
pub(crate) fn for_view(world: &acacia_ecs::World, base: &Atmosphere) -> Option<Atmosphere> {
    let zones = acacia_render::CurrentRenderZones::current(world);
    for_query(world, base, zones.as_deref())
}

#[cfg(all(test, feature = "runtime-render"))]
#[path = "tests/atmosphere_zone.rs"]
mod tests;
