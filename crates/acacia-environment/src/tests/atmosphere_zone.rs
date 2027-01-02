use super::*;
use acacia_core::AssetId;
#[cfg(feature = "authoring")]
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::{World, WorldTransform3D};
use acacia_loader::Handle;
use acacia_zone::engine::ZoneProfileHandle;
#[cfg(feature = "authoring")]
use acacia_zone::engine::encode_zone_profile;
use acacia_zone::engine::insert_zone_override;
use acacia_zone::{Zone3D, ZoneProfile};

fn world(value: AtmosphereOverride, weight: f32) -> World {
    let mut world = World::new();
    acacia_zone::engine::install_zones(&mut world);
    crate::zone_overrides::ZoneOverrides::register(&mut world);
    let binding = world
        .resource::<acacia_zone::ZoneOverrideRegistry>()
        .register()
        .unwrap();
    let mut authored = ZoneProfile::default();
    insert_zone_override(&mut authored, &binding, value).unwrap();
    let profile = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&profile));
    assert!(acacia_loader::engine::handle_set_loaded(&profile, authored));
    let zone = world.spawn();
    world.insert(
        zone,
        Zone3D::default()
            .with_profile_handle(profile)
            .with_weight(weight)
            .unwrap(),
    );
    world.insert(zone, WorldTransform3D::default());
    acacia_zone::engine::prepare_zones(&mut world);
    world
}

#[test]
fn disabled_and_invalid_overrides_preserve_valid_medium_semantics() {
    let base = Atmosphere::default();
    let disabled = AtmosphereOverride {
        enabled: SettingOverride::set(false),
        ..Default::default()
    };
    assert_eq!(
        at_point(&world(disabled.clone(), 0.49), &base, Vec3::ZERO, u32::MAX),
        Some(base.clone())
    );
    assert_eq!(at_point(&world(disabled, 0.5), &base, Vec3::ZERO, u32::MAX), None);
    let invalid = AtmosphereOverride {
        haze: SettingOverride::set(-1.0),
        ..Default::default()
    };
    assert!(acacia_zone::ZoneOverride::encode_fields(&invalid).is_err());
    // An invalid value written directly via Rust API fails checked insert and leaves profile untouched.
    let mut check_world = World::new();
    acacia_zone::engine::install_zones(&mut check_world);
    crate::zone_overrides::ZoneOverrides::register(&mut check_world);
    let binding = check_world
        .resource::<acacia_zone::ZoneOverrideRegistry>()
        .register()
        .unwrap();
    let mut checked = ZoneProfile::default();
    assert!(insert_zone_override(&mut checked, &binding, invalid).is_err());
    assert_eq!(checked.type_names().count(), 0);
}

#[cfg(feature = "authoring")]
#[test]
fn registered_profile_roundtrips_and_blends_authored_atmosphere_fields() {
    let mut app = acacia_app::App::new();
    app.add_plugin(crate::EnvironmentPlugin);
    let value = AtmosphereOverride {
        sea_level: SettingOverride::set(80.0),
        planet_radius: SettingOverride::set(7000.0),
        thickness: SettingOverride::set(80.0),
        rayleigh: SettingOverride::set(Vector3::splat(0.03)),
        mie: SettingOverride::set(Vector3::splat(0.004)),
        ozone: SettingOverride::set(Vector3::splat(0.002)),
        haze: SettingOverride::set(3.0),
        ground_albedo: SettingOverride::set(Vector3::splat(0.4)),
        ..Default::default()
    };
    let mut authored = ZoneProfile::default();
    let binding = app
        .world
        .resource::<acacia_zone::ZoneOverrideRegistry>()
        .register()
        .unwrap();
    insert_zone_override(&mut authored, &binding, value.clone()).unwrap();
    let document = encode_zone_profile(&authored).unwrap();
    let registry = app.world.resource::<acacia_zone::ZoneOverrideRegistry>();
    let loaded = acacia_zone::engine::decode_zone_profile(&document, &registry).unwrap();
    assert_eq!(
        loaded.get(&registry.register::<AtmosphereOverride>().unwrap()).unwrap(),
        Some(value.clone())
    );
    assert_eq!(encode_zone_profile(&loaded).unwrap(), document);
    let base = Atmosphere::default();
    let blended = at_point(&world(value.clone(), 0.5), &base, Vec3::ZERO, u32::MAX).unwrap();
    assert_eq!(blended.sea_level, base.sea_level * 0.5 + value.sea_level.value * 0.5);
    assert_eq!(
        blended.planet_radius,
        base.planet_radius * 0.5 + value.planet_radius.value * 0.5
    );
    assert_eq!(blended.thickness, base.thickness * 0.5 + value.thickness.value * 0.5);
    assert_eq!(
        blended.rayleigh,
        ((base.rayleigh * 0.5).to_glam() + value.rayleigh.value.to_glam() * 0.5).to_script()
    );
    assert_eq!(
        blended.mie,
        ((base.mie * 0.5).to_glam() + value.mie.value.to_glam() * 0.5).to_script()
    );
    assert_eq!(
        blended.ozone,
        ((base.ozone * 0.5).to_glam() + value.ozone.value.to_glam() * 0.5).to_script()
    );
    assert_eq!(blended.haze, base.haze * 0.5 + value.haze.value * 0.5);
    assert_eq!(
        blended.ground_albedo,
        ((base.ground_albedo * 0.5).to_glam() + value.ground_albedo.value.to_glam() * 0.5).to_script()
    );
}
