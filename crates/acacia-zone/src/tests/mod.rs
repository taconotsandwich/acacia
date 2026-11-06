use acacia_core::AssetId;
use acacia_ecs::{Entity, GlobalTransform3D, World};
use acacia_loader::Handle;
use glam::{Quat, Vec3};

use crate::{
    Zone3D, ZoneOverride, ZoneParameters, ZoneProfile, ZoneShape3D, ZoneValue, Zones, install,
    register_zone_override,
};

mod asset;
mod budget;
mod descriptor;
mod evaluate;
mod registry;
mod zone2d;

/// A stand-in for an engine system's override: two lerped parameters and a
/// stepped switch.
#[derive(Debug, Clone, PartialEq, Default)]
struct Fog {
    density: ZoneValue<f32>,
    color: ZoneValue<Vec3>,
    enabled: ZoneValue<bool>,
}

impl ZoneOverride for Fog {
    const TYPE_NAME: &'static str = "acacia.zone.tests.Fog";

    fn parameters(parameters: &mut ZoneParameters<Self>) {
        parameters
            .lerp("density", |fog| &fog.density, |fog| &mut fog.density)
            .lerp("color", |fog| &fog.color, |fog| &mut fog.color)
            .step("enabled", |fog| &fog.enabled, |fog| &mut fog.enabled);
    }
}

/// A second override type, which no zone in most tests carries.
#[derive(Debug, Clone, PartialEq, Default)]
struct Wind {
    speed: ZoneValue<f32>,
}

impl ZoneOverride for Wind {
    const TYPE_NAME: &'static str = "acacia.zone.tests.Wind";

    fn parameters(parameters: &mut ZoneParameters<Self>) {
        parameters.lerp("speed", |wind| &wind.speed, |wind| &mut wind.speed);
    }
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
    install(&mut world);
    register_zone_override::<Fog>(&mut world);
    register_zone_override::<Wind>(&mut world);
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
    zone(ZoneShape3D::Global, ZoneProfile::new().with(fog(density)))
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
    world.add_component(entity, zone);
    if let Some(transform) = transform {
        world.add_component(entity, transform);
    }
    entity
}

fn evaluate(world: &World, point: Vec3) -> Fog {
    Zones::evaluate(world, point, u32::MAX, base())
}

fn density_at(world: &World, point: Vec3) -> f32 {
    evaluate(world, point).density.value
}
