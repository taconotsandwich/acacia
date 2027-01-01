use acacia_core::{AssetId, AssetRef, SettingOverride, Vector3};
use acacia_curve::Curve;
use acacia_ecs::{Entity, World, WorldTransform3D};
use acacia_loader::Handle;
use glam::{Quat, Vec3};

use crate::engine::{
    encode_zone_profile, evaluate_zones_2d, evaluate_zones_3d, insert_zone_override, install_zones, prepare_zones,
    query_zones_2d, query_zones_3d,
};
use crate::{
    Zone3D, ZoneHit, ZoneLayerMask, ZoneOverride, ZoneOverrideRegistry, ZoneProfile, ZoneShape3D, ZoneType, Zones,
};

mod asset;
mod bad_values;
mod budget;
mod descriptor;
mod evaluate;
mod registry;
mod snapshot;
mod zone2d;

/// A stand-in for an engine system's override: two lerped parameters and a
/// stepped switch.
#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.Fog", resolve_mode = Ordered)]
struct Fog {
    #[zone_field(blend = Lerp)]
    density: SettingOverride<f32>,
    #[zone_field(blend = Lerp)]
    color: SettingOverride<Vector3>,
    #[zone_field(blend = Step)]
    enabled: SettingOverride<bool>,
}

/// A second override type, which no zone in most tests carries.
#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.Wind", resolve_mode = Ordered)]
struct Wind {
    #[zone_field(blend = Lerp)]
    speed: SettingOverride<f32>,
}

/// The value a system starts from before any zone applies.
fn base() -> Fog {
    Fog {
        density: SettingOverride::inherit(0.0),
        color: SettingOverride::inherit(Vector3::ZERO),
        enabled: SettingOverride::inherit(false),
    }
}

/// A fog override that sets every parameter.
fn fog(density: f32) -> Fog {
    Fog {
        density: SettingOverride::set(density),
        color: SettingOverride::set(Vector3::splat(density)),
        enabled: SettingOverride::set(true),
    }
}

fn world() -> World {
    let mut world = World::new();
    install_zones(&mut world);
    let registry = world.resource::<ZoneOverrideRegistry>();
    let batch = registry.begin_registration("zone-tests").unwrap();
    batch.register::<Fog>().unwrap();
    batch.register::<Wind>().unwrap();
    batch.commit().unwrap();
    drop(registry);
    world
}

fn loaded(profile: ZoneProfile) -> Handle<ZoneProfile> {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, profile));
    handle
}

fn zone(shape: ZoneShape3D, profile: ZoneProfile) -> Zone3D {
    Zone3D {
        shape,
        profile: loaded(profile),
        ..Zone3D::default()
    }
}

fn global(density: f32) -> Zone3D {
    zone(ZoneShape3D::Global, profile(fog(density)))
}

fn transform(position: Vec3) -> WorldTransform3D {
    acacia_ecs::engine::world_transform_3d(position, Quat::IDENTITY, Vec3::ONE)
}

/// Spawn `zone` placed by `transform`, or unplaced when `None`.
fn spawn(world: &mut World, zone: Zone3D, transform: Option<WorldTransform3D>) -> Entity {
    let entity = world.spawn();
    set_zone(world, entity, zone);
    if let Some(transform) = transform {
        world.add_component(entity, transform);
    }
    entity
}

fn set_zone(world: &mut World, entity: Entity, zone: Zone3D) {
    bind_profile(world, &zone.profile);
    world.add_component(entity, zone);
}

fn evaluate(world: &mut World, point: Vec3) -> Fog {
    prepare_zones(world);
    let registry = world.resource::<ZoneOverrideRegistry>().clone();
    let fog_type = binding::<Fog>(&registry);
    evaluate_zones_3d(world, point, ZoneLayerMask::ALL, &fog_type, base()).unwrap()
}

fn density_at(world: &mut World, point: Vec3) -> f32 {
    evaluate(world, point).density.value
}

fn binding<T: ZoneOverride>(registry: &ZoneOverrideRegistry) -> ZoneType<T> {
    registry.bind(&T::schema().type_name).unwrap().try_into().unwrap()
}

fn test_registry() -> ZoneOverrideRegistry {
    let registry = ZoneOverrideRegistry::default();
    let batch = registry.begin_registration("zone-tests").unwrap();
    batch.register::<Fog>().unwrap();
    batch.register::<Wind>().unwrap();
    batch.commit().unwrap();
    registry
}

fn profile<T: ZoneOverride>(value: T) -> ZoneProfile {
    profile_of(&binding::<T>(&test_registry()), value)
}

/// A profile holding `value` as its one override, under `binding`.
fn profile_of<T>(binding: &ZoneType<T>, value: T) -> ZoneProfile {
    let mut profile = ZoneProfile::default();
    insert_zone_override(&mut profile, binding, value).unwrap();
    profile
}

fn bind_profile(world: &World, handle: &Handle<ZoneProfile>) {
    if let Some(profile) = handle.get() {
        let registry = world.resource::<ZoneOverrideRegistry>();
        let bytes = encode_zone_profile(&profile).unwrap();
        assert!(acacia_loader::engine::handle_reload_with(
            handle,
            ZoneProfile::decode_bytes(&bytes, &registry).unwrap()
        ));
    }
}

mod contracts;
