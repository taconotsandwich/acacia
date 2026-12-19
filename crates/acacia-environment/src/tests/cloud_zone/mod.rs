use super::*;
use acacia_core::SettingOverride;
use acacia_core::{AssetId, Entity};
use acacia_ecs::{World, WorldTransform3D};
use acacia_loader::Handle;
use acacia_render::CurrentRenderZones;
use acacia_zone::{Zone3D, ZoneLayerMask, ZoneProfile, ZoneQuery, ZoneShape3D, Zones};
use glam::Vec3;

use crate::VolumetricClouds;
use crate::cloud_zone::CloudCoverageOverride;

fn world(coverage: f32) -> (World, Entity) {
    let mut world = World::new();
    acacia_zone::Zones::install(&mut world);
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

fn zone(world: &mut World, value: CloudCoverageOverride, mut zone: Zone3D, center: Vec3) {
    let profile = Handle::new(AssetId::new());
    assert!(profile.set_loading());
    assert!(
        profile.set_loaded(
            ZoneProfile::new()
                .with(
                    &world
                        .resource::<acacia_zone::ZoneOverrideRegistry>()
                        .register()
                        .unwrap(),
                    value
                )
                .unwrap()
        )
    );
    zone.profile = profile;
    let entity = world.spawn();
    world.insert(entity, zone);
    world.insert(
        entity,
        WorldTransform3D {
            position: center,
            ..Default::default()
        },
    );
}

fn coverage(value: f32) -> CloudCoverageOverride {
    CloudCoverageOverride {
        coverage: SettingOverride::set(value),
    }
}

fn query(world: &mut World, point: Vec3, layers: u32) {
    Zones::prepare(world);
    let query = ZoneQuery::Query3D(Zones::query_3d(world, point, ZoneLayerMask::new(layers)).unwrap());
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
    let batch = world
        .resource::<acacia_zone::ZoneOverrideRegistry>()
        .begin_registration("other-package")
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
        Zone3D {
            shape: ZoneShape3D::Sphere { radius: 2.0 },
            layers: 2,
            ..Default::default()
        },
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
        CloudCoverageOverride::default(),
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
        Zone3D {
            layers: 2,
            ..Default::default()
        },
        Vec3::ZERO,
    );
    zone(
        &mut world,
        coverage(0.8),
        Zone3D {
            shape: ZoneShape3D::Sphere { radius: 2.0 },
            blend_distance: 2.0,
            weight: 0.5,
            priority: 10,
            layers: 2,
            ..Default::default()
        },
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
            .register::<CloudCoverageOverride>()
            .unwrap();
        let err = ZoneProfile::new().with(&binding, coverage(invalid)).unwrap_err();
        assert_eq!(err.code, acacia_zone::ZoneErrorCode::InvalidValue);
        assert_eq!(coverage(invalid).apply(&base), base);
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
    let document = ZoneProfile::new()
        .with(
            &app.world
                .resource::<acacia_zone::ZoneOverrideRegistry>()
                .register()
                .unwrap(),
            value.clone(),
        )
        .unwrap()
        .encode()
        .unwrap();
    let registry = app.world.resource::<acacia_zone::ZoneOverrideRegistry>();
    let loaded = ZoneProfile::decode(&document, &registry).unwrap();
    assert_eq!(
        loaded
            .get(&registry.register::<CloudCoverageOverride>().unwrap())
            .unwrap(),
        Some(value.clone())
    );
    assert_eq!(loaded.encode().unwrap(), document);
    let (mut world, entity) = world(0.2);
    let base = world.get_component::<VolumetricClouds>(entity).unwrap().clone();
    zone(
        &mut world,
        value,
        Zone3D {
            weight: 0.5,
            ..Default::default()
        },
        Vec3::ZERO,
    );
    Zones::prepare(&mut world);
    assert_eq!(crate::cloud_zone::at_point(&world, &base, Vec3::ZERO, 1).coverage, 0.5);
}
