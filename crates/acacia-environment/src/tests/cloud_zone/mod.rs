use super::*;
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Entity, SettingOverride};
use acacia_ecs::World;
use acacia_loader::Handle;
use acacia_render::CurrentRenderZones;
use acacia_zone::engine::ZoneProfileHandle;
#[cfg(feature = "authoring")]
use acacia_zone::engine::encode_zone_profile;
use acacia_zone::engine::{insert_zone_override, prepare_zones, query_zones_3d};
use acacia_zone::{Zone3D, ZoneLayerMask, ZoneProfile, ZoneQuery, ZoneShape3D};
use glam::Vec3;

use crate::VolumetricClouds;
use crate::cloud_zone::VolumetricCloudsOverride;

fn world(coverage: f32) -> (World, Entity) {
    let mut world = World::new();
    acacia_zone::engine::install_zones(&mut world);
    world.register_component::<VolumetricClouds>("VolumetricClouds");
    crate::zone_overrides::ZoneOverrides::register(&mut world);
    let cloud = world.spawn();
    world.insert(
        cloud,
        VolumetricClouds {
            coverage,
            ..Default::default()
        },
    );
    (world, cloud)
}

fn zone(world: &mut World, value: VolumetricCloudsOverride, mut zone: Zone3D, center: Vec3) {
    let binding = world
        .resource::<acacia_zone::ZoneOverrideRegistry>()
        .register()
        .unwrap();
    let mut authored = ZoneProfile::default();
    insert_zone_override(&mut authored, &binding, value).unwrap();
    let profile = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&profile));
    assert!(acacia_loader::engine::handle_set_loaded(&profile, authored));
    zone.set_profile_handle(profile);
    let entity = world.spawn();
    world.insert(entity, zone);
    world.insert(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(center.to_script())
            .to_world(),
    );
}

fn coverage(value: f32) -> VolumetricCloudsOverride {
    VolumetricCloudsOverride {
        coverage: SettingOverride::set(value),
    }
}

fn query(world: &mut World, point: Vec3, layers: u32) {
    prepare_zones(world);
    let query = ZoneQuery::Query3D(query_zones_3d(world, point, ZoneLayerMask::new(layers)).unwrap());
    world.insert_resource(CurrentRenderZones { query, anchor: None });
}

fn view_query(world: &World) -> CloudQuery {
    CloudQuery::View(world.get_resource::<CurrentRenderZones>().map(|zones| zones.clone()))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.environment.test.Other", resolve_mode = Ordered)]
struct OtherPackageOverride {
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(0.0), max: Some(1.0) })]
    value: SettingOverride<f32>,
}

#[test]
fn zones_still_resolve_after_another_package_registers() {
    let (mut world, _) = world(0.2);
    zone(&mut world, coverage(1.0), Zone3D::default(), Vec3::ZERO);
    let batch = acacia_zone::engine::begin_zone_registration(
        &world.resource::<acacia_zone::ZoneOverrideRegistry>(),
        "other-package",
    )
    .unwrap();
    batch.register::<OtherPackageOverride>().unwrap();
    batch.commit().unwrap();
    query(&mut world, Vec3::ZERO, 1);
    let selected = field::clouds_for_query(&world, view_query(&world));
    assert_eq!(selected.unwrap().coverage, 1.0);
}

#[test]
fn a_positive_zone_resolves_before_the_zero_coverage_gate() {
    let (mut world, _) = world(0.0);
    zone(&mut world, coverage(1.0), Zone3D::default(), Vec3::ZERO);
    query(&mut world, Vec3::ZERO, 1);
    let selected = field::clouds_for_query(&world, view_query(&world));
    assert!(
        selected.is_some(),
        "a valid base-zero cloud must survive a positive coverage zone"
    );
    assert_eq!(selected.unwrap().coverage, 1.0);
}

#[test]
fn view_coverage_uses_each_output_query_and_capture_uses_the_stable_origin() {
    let (mut world, _) = world(0.2);
    zone(
        &mut world,
        coverage(0.8),
        Zone3D::default()
            .with_shape(ZoneShape3D::sphere(2.0))
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(2)),
        Vec3::X * 10.0,
    );
    query(&mut world, Vec3::ZERO, 1);
    assert_eq!(
        field::clouds_for_query(&world, view_query(&world)).unwrap().coverage,
        0.2
    );
    query(&mut world, Vec3::X * 10.0, 2);
    assert_eq!(
        field::clouds_for_query(&world, CloudQuery::EnvironmentOrigin)
            .unwrap()
            .coverage,
        0.2
    );
    assert_eq!(
        field::clouds_for_query(&world, view_query(&world)).unwrap().coverage,
        0.8
    );
    query(&mut world, Vec3::ZERO, 2);
    assert_eq!(
        field::clouds_for_query(&world, view_query(&world)).unwrap().coverage,
        0.2
    );
}

#[test]
fn coverage_inherits_then_uses_existing_layer_priority_and_spatial_weights() {
    let (mut world, _) = world(0.2);
    zone(
        &mut world,
        VolumetricCloudsOverride::default(),
        Zone3D::default(),
        Vec3::ZERO,
    );
    query(&mut world, Vec3::ZERO, 1);
    assert_eq!(
        field::clouds_for_query(&world, view_query(&world)).unwrap().coverage,
        0.2
    );
    zone(
        &mut world,
        coverage(0.4),
        Zone3D::default().with_layers(acacia_zone::ZoneLayerMask::new(2)),
        Vec3::ZERO,
    );
    zone(
        &mut world,
        coverage(0.8),
        Zone3D::default()
            .with_shape(ZoneShape3D::sphere(2.0))
            .unwrap()
            .with_blend_distance(2.0)
            .unwrap()
            .with_weight(0.5)
            .unwrap()
            .with_priority(10)
            .with_layers(acacia_zone::ZoneLayerMask::new(2)),
        Vec3::X * 10.0,
    );
    query(&mut world, Vec3::X * 13.0, 2);
    assert!((field::clouds_for_query(&world, view_query(&world)).unwrap().coverage - 0.5).abs() < 1.0e-6);
    assert_eq!(
        field::clouds_for_query(&world, CloudQuery::EnvironmentOrigin)
            .unwrap()
            .coverage,
        0.4
    );
}

#[test]
fn invalid_resolved_coverage_preserves_every_authored_medium_field() {
    for invalid in [-0.1, 1.1, f32::NAN, f32::INFINITY] {
        let (mut world, entity) = world(0.3);
        let base = world.get_component::<VolumetricClouds>(entity).unwrap().clone();
        let binding = world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register::<VolumetricCloudsOverride>()
            .unwrap();
        let err = insert_zone_override(&mut ZoneProfile::default(), &binding, coverage(invalid)).unwrap_err();
        assert_eq!(err.code, acacia_zone::ZoneErrorCode::InvalidValue);
        query(&mut world, Vec3::ZERO, 1);
        let zones = world.get_resource::<CurrentRenderZones>().map(|zones| zones.clone());
        assert_eq!(crate::cloud_zone::for_query(&base, zones.as_ref()), base);
        assert_eq!(crate::cloud_zone::at_point(&world, &base, Vec3::ZERO, 1), base);
    }
}

#[test]
fn a_zero_zone_does_not_switch_to_a_different_authored_cloud() {
    let (mut world, _) = world(0.8);
    let other = world.spawn();
    world.insert(
        other,
        VolumetricClouds {
            coverage: 1.0,
            ..Default::default()
        },
    );
    zone(&mut world, coverage(0.0), Zone3D::default(), Vec3::ZERO);
    query(&mut world, Vec3::ZERO, 1);
    assert!(
        field::clouds_for_query(&world, view_query(&world)).is_none(),
        "selection must remain one field even when its resolved coverage is zero"
    );
}

#[cfg(feature = "authoring")]
#[test]
fn registered_profile_roundtrips_coverage_and_blends_the_authored_value() {
    let mut app = acacia_app::App::new();
    app.add_plugin(crate::EnvironmentPlugin);
    let value = coverage(0.8);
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
        loaded
            .get(&registry.register::<VolumetricCloudsOverride>().unwrap())
            .unwrap(),
        Some(value.clone())
    );
    assert_eq!(encode_zone_profile(&loaded).unwrap(), document);
    let (mut world, entity) = world(0.2);
    let base = world.get_component::<VolumetricClouds>(entity).unwrap().clone();
    zone(
        &mut world,
        value,
        Zone3D::default().with_weight(0.5).unwrap(),
        Vec3::ZERO,
    );
    prepare_zones(&mut world);
    assert_eq!(crate::cloud_zone::at_point(&world, &base, Vec3::ZERO, 1).coverage, 0.5);
}
