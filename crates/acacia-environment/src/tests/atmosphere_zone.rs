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
            &acacia_binary::binary_value::encode(&document).unwrap(),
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
