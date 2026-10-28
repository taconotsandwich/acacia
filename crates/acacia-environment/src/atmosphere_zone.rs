use acacia_zone::{ZoneOverride, ZoneParameters, ZoneValue};
use glam::Vec3;

use crate::Atmosphere;

// This is the native schema of the existing ZoneProfile asset, consumed by
// both Rust and managed Zone3D profile references.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AtmosphereOverride {
    pub enabled: ZoneValue<bool>,
    pub sea_level: ZoneValue<f32>,
    pub planet_radius: ZoneValue<f32>,
    pub thickness: ZoneValue<f32>,
    pub rayleigh: ZoneValue<Vec3>,
    pub mie: ZoneValue<Vec3>,
    pub ozone: ZoneValue<Vec3>,
    pub haze: ZoneValue<f32>,
    pub ground_albedo: ZoneValue<Vec3>,
}

impl AtmosphereOverride {
    pub(crate) fn inherit(scene: &Atmosphere) -> Self {
        Self {
            enabled: ZoneValue::inherit(true),
            sea_level: ZoneValue::inherit(scene.sea_level),
            planet_radius: ZoneValue::inherit(scene.planet_radius),
            thickness: ZoneValue::inherit(scene.thickness),
            rayleigh: ZoneValue::inherit(scene.rayleigh),
            mie: ZoneValue::inherit(scene.mie),
            ozone: ZoneValue::inherit(scene.ozone),
            haze: ZoneValue::inherit(scene.haze),
            ground_albedo: ZoneValue::inherit(scene.ground_albedo),
        }
    }
}

impl Default for AtmosphereOverride {
    fn default() -> Self {
        Self::inherit(&Atmosphere::default())
    }
}

impl ZoneOverride for AtmosphereOverride {
    const TYPE_NAME: &'static str = "acacia.environment.Atmosphere";
    fn parameters(parameters: &mut ZoneParameters<Self>) {
        parameters.step("enabled", |zone| &zone.enabled, |zone| &mut zone.enabled);
        parameters.lerp(
            "sea_level",
            |zone| &zone.sea_level,
            |zone| &mut zone.sea_level,
        );
        parameters.lerp(
            "planet_radius",
            |zone| &zone.planet_radius,
            |zone| &mut zone.planet_radius,
        );
        parameters.lerp(
            "thickness",
            |zone| &zone.thickness,
            |zone| &mut zone.thickness,
        );
        parameters.lerp("rayleigh", |zone| &zone.rayleigh, |zone| &mut zone.rayleigh);
        parameters.lerp("mie", |zone| &zone.mie, |zone| &mut zone.mie);
        parameters.lerp("ozone", |zone| &zone.ozone, |zone| &mut zone.ozone);
        parameters.lerp("haze", |zone| &zone.haze, |zone| &mut zone.haze);
        parameters.lerp(
            "ground_albedo",
            |zone| &zone.ground_albedo,
            |zone| &mut zone.ground_albedo,
        );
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
pub(crate) fn at_point(
    world: &acacia_ecs::World,
    base: &Atmosphere,
    point: Vec3,
    layers: u32,
) -> Option<Atmosphere> {
    acacia_zone::Zones::evaluate(world, point, layers, AtmosphereOverride::inherit(base))
        .apply(base)
}

#[cfg(feature = "runtime-render")]
pub(crate) fn for_query(
    world: &acacia_ecs::World,
    base: &Atmosphere,
    zones: Option<&acacia_render::CurrentRenderZones>,
) -> Option<Atmosphere> {
    zones.map_or_else(
        || Some(base.clone()),
        |zones| {
            zones
                .evaluate(world, AtmosphereOverride::inherit(base))
                .apply(base)
        },
    )
}

#[cfg(feature = "runtime-render")]
pub(crate) fn for_view(world: &acacia_ecs::World, base: &Atmosphere) -> Option<Atmosphere> {
    let zones = world.get_resource::<acacia_render::CurrentRenderZones>();
    for_query(world, base, zones.as_deref())
}

#[cfg(all(test, feature = "runtime-render"))]
#[path = "tests/atmosphere_zone.rs"]
mod tests;
