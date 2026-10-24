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
pub(crate) fn for_view(world: &acacia_ecs::World, base: &Atmosphere) -> Option<Atmosphere> {
    world
        .get_resource::<acacia_render::CurrentRenderZones>()
        .map_or_else(
            || Some(base.clone()),
            |zones| {
                zones
                    .evaluate(world, AtmosphereOverride::inherit(base))
                    .apply(base)
            },
        )
}

#[cfg(all(test, feature = "runtime-render"))]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_ecs::{GlobalTransform3D, World};
    use acacia_loader::Handle;
    use acacia_zone::{Zone3D, ZoneProfile};

    fn world(value: AtmosphereOverride, weight: f32) -> World {
        let mut world = World::new();
        acacia_zone::install(&mut world);
        acacia_zone::register_zone_override::<AtmosphereOverride>(&mut world);
        let profile = Handle::new(AssetId::new());
        assert!(profile.set_loading());
        assert!(profile.set_loaded(ZoneProfile::new().with(value)));
        let zone = world.spawn();
        world.insert(
            zone,
            Zone3D {
                profile,
                weight,
                ..Default::default()
            },
        );
        world.insert(zone, GlobalTransform3D::default());
        world
    }

    #[test]
    fn disabled_and_invalid_overrides_preserve_valid_medium_semantics() {
        let base = Atmosphere::default();
        let disabled = AtmosphereOverride {
            enabled: ZoneValue::set(false),
            ..Default::default()
        };
        assert_eq!(
            at_point(&world(disabled.clone(), 0.49), &base, Vec3::ZERO, u32::MAX),
            Some(base.clone())
        );
        assert_eq!(
            at_point(&world(disabled, 0.5), &base, Vec3::ZERO, u32::MAX),
            None
        );
        let invalid = AtmosphereOverride {
            haze: ZoneValue::set(-1.0),
            ..Default::default()
        };
        assert_eq!(
            at_point(&world(invalid, 1.0), &base, Vec3::ZERO, u32::MAX),
            Some(base)
        );
    }

    #[cfg(feature = "authoring")]
    #[test]
    fn registered_profile_roundtrips_and_blends_authored_atmosphere_fields() {
        use acacia_loader::{AssetLoader, LoadContext};
        let mut app = acacia_app::App::new();
        app.add_plugin(crate::EnvironmentPlugin);
        let value = AtmosphereOverride {
            sea_level: ZoneValue::set(80.0),
            planet_radius: ZoneValue::set(7000.0),
            thickness: ZoneValue::set(80.0),
            rayleigh: ZoneValue::set(Vec3::splat(0.03)),
            mie: ZoneValue::set(Vec3::splat(0.004)),
            ozone: ZoneValue::set(Vec3::splat(0.002)),
            haze: ZoneValue::set(3.0),
            ground_albedo: ZoneValue::set(Vec3::splat(0.4)),
            ..Default::default()
        };
        let document = ZoneProfile::new().with(value.clone()).to_value().unwrap();
        let registry = app.world.resource::<acacia_zone::ZoneOverrideRegistry>();
        let loaded = registry
            .loader()
            .load(
                &acacia_binary::binary_value::encode(&document),
                &mut LoadContext::new(AssetId::new()),
            )
            .unwrap();
        assert_eq!(loaded.get::<AtmosphereOverride>(), Some(&value));
        assert_eq!(loaded.to_value().unwrap(), document);
        let base = Atmosphere::default();
        let blended = at_point(&world(value.clone(), 0.5), &base, Vec3::ZERO, u32::MAX).unwrap();
        assert_eq!(
            blended.sea_level,
            base.sea_level * 0.5 + value.sea_level.value * 0.5
        );
        assert_eq!(
            blended.planet_radius,
            base.planet_radius * 0.5 + value.planet_radius.value * 0.5
        );
        assert_eq!(
            blended.thickness,
            base.thickness * 0.5 + value.thickness.value * 0.5
        );
        assert_eq!(
            blended.rayleigh,
            base.rayleigh * 0.5 + value.rayleigh.value * 0.5
        );
        assert_eq!(blended.mie, base.mie * 0.5 + value.mie.value * 0.5);
        assert_eq!(blended.ozone, base.ozone * 0.5 + value.ozone.value * 0.5);
        assert_eq!(blended.haze, base.haze * 0.5 + value.haze.value * 0.5);
        assert_eq!(
            blended.ground_albedo,
            base.ground_albedo * 0.5 + value.ground_albedo.value * 0.5
        );
    }
}
