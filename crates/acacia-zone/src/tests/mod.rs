use acacia_core::AssetId;
use acacia_ecs::{Entity, GlobalTransform3D, World};
use acacia_loader::Handle;
use glam::{Quat, Vec3};

use crate::{
    Zone3D, ZoneLayerMask, ZoneOverride, ZoneOverrideRegistry, ZoneProfile, ZoneShape3D, ZoneType, ZoneValue, Zones,
};

mod asset;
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
    density: ZoneValue<f32>,
    #[zone_field(blend = Lerp)]
    color: ZoneValue<Vec3>,
    #[zone_field(blend = Step)]
    enabled: ZoneValue<bool>,
}

/// A second override type, which no zone in most tests carries.
#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.Wind", resolve_mode = Ordered)]
struct Wind {
    #[zone_field(blend = Lerp)]
    speed: ZoneValue<f32>,
}

/// The value a system starts from before any zone applies.
fn base() -> Fog {
    Fog {
        density: ZoneValue::inherit(0.0),
        color: ZoneValue::inherit(Vec3::ZERO),
        enabled: ZoneValue::inherit(false),
    }
}

/// A fog override that sets every parameter.
fn fog(density: f32) -> Fog {
    Fog {
        density: ZoneValue::set(density),
        color: ZoneValue::set(Vec3::splat(density)),
        enabled: ZoneValue::set(true),
    }
}

fn world() -> World {
    let mut world = World::new();
    Zones::install(&mut world);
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
    assert!(handle.set_loading());
    assert!(handle.set_loaded(profile));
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

fn transform(position: Vec3) -> GlobalTransform3D {
    GlobalTransform3D {
        position,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    }
}

/// Spawn `zone` placed by `transform`, or unplaced when `None`.
fn spawn(world: &mut World, zone: Zone3D, transform: Option<GlobalTransform3D>) -> Entity {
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
    Zones::prepare(world);
    let registry = world.resource::<ZoneOverrideRegistry>().clone();
    let fog_type = binding::<Fog>(&registry);
    Zones::evaluate_3d(world, point, ZoneLayerMask::ALL, &fog_type, base()).unwrap()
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
    let registry = test_registry();
    ZoneProfile::new().with(&binding::<T>(&registry), value).unwrap()
}

fn bind_profile(world: &World, handle: &Handle<ZoneProfile>) {
    if let Some(profile) = handle.get() {
        let registry = world.resource::<ZoneOverrideRegistry>();
        let bytes = profile.encode().unwrap();
        assert!(handle.reload_with(ZoneProfile::decode(&bytes, &registry).unwrap()));
    }
}

mod contracts;
