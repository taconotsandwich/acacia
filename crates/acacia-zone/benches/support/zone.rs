use std::{hint::black_box, time::Duration};

use acacia_benchmark_support::{Instructions, criterion_case};
use acacia_core::AssetId;
use acacia_ecs::{GlobalTransform2D, GlobalTransform3D, World};
use acacia_loader::Handle;
use criterion::Criterion;
use glam::{Quat, Vec2, Vec3};

use super::zone_api::{
    Zone2D, Zone3D, ZoneLayerMask, ZoneOverride, ZoneOverrideRegistry, ZoneProfile, ZoneShape2D, ZoneShape3D, ZoneType,
    ZoneValue, Zones,
};

pub const ZONES: usize = 256;
pub const REALTIME_BUDGET: Duration = Duration::from_micros(50);

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.Fog", resolve_mode = Ordered)]
pub struct Fog {
    #[zone_field(blend = Lerp)]
    pub density: ZoneValue<f32>,
    #[zone_field(blend = Lerp)]
    pub color: ZoneValue<Vec3>,
    #[zone_field(blend = Step)]
    pub enabled: ZoneValue<bool>,
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.Wind", resolve_mode = Ordered)]
struct Wind {
    #[zone_field(blend = Lerp)]
    speed: ZoneValue<f32>,
}

pub fn base() -> Fog {
    Fog {
        density: ZoneValue::inherit(0.0),
        color: ZoneValue::inherit(Vec3::ZERO),
        enabled: ZoneValue::inherit(false),
    }
}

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

/// Every zone reaches all eight evaluation points and blends every parameter.
pub fn crowded_world() -> World {
    let mut world = world();
    for index in 0..ZONES {
        let shape = match index % 3 {
            0 => ZoneShape3D::Global,
            1 => ZoneShape3D::Box { size: Vec3::splat(8.0) },
            _ => ZoneShape3D::Sphere { radius: 2.0 },
        };
        let offset = index as f32 / ZONES as f32;
        let zone = Zone3D {
            shape,
            priority: (index * 7 % 13) as i32 - 6,
            blend_distance: 4.0,
            weight: 0.5 + offset * 0.5,
            profile: loaded(ZoneProfile::new().with(&binding::<Fog>(&world), fog(offset)).unwrap()),
            ..Zone3D::default()
        };
        let entity = world.spawn();
        world.add_component(entity, zone);
        world.add_component(
            entity,
            GlobalTransform3D {
                position: Vec3::new(offset * 3.0, -offset, offset * 2.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
    }
    world
}

/// The same shape mix, priorities and fully overridden profiles in 2D.
pub fn crowded_world_2d() -> World {
    let mut world = world();
    for index in 0..ZONES {
        let shape = match index % 3 {
            0 => ZoneShape2D::Global,
            1 => ZoneShape2D::Rect { size: Vec2::splat(8.0) },
            _ => ZoneShape2D::Circle { radius: 2.0 },
        };
        let offset = index as f32 / ZONES as f32;
        let zone = Zone2D {
            shape,
            priority: (index * 7 % 13) as i32 - 6,
            blend_distance: 4.0,
            weight: 0.5 + offset * 0.5,
            profile: loaded(ZoneProfile::new().with(&binding::<Fog>(&world), fog(offset)).unwrap()),
            ..Zone2D::default()
        };
        let entity = world.spawn();
        world.add_component(entity, zone);
        world.add_component(
            entity,
            GlobalTransform2D {
                position: Vec2::new(offset * 3.0, -offset),
                ..GlobalTransform2D::identity()
            },
        );
    }
    world
}

pub fn run(criterion: &mut Criterion<Instructions>) {
    eprintln!("zone evaluation realtime budget: {REALTIME_BUDGET:?} per evaluation");
    let mut group = criterion.benchmark_group("zone");
    let mut world = crowded_world();
    Zones::prepare(&mut world);
    let fog_3d = binding::<Fog>(&world);
    criterion_case!(group, "zone.evaluate-256.3d", |bencher| {
        bencher.iter(|| {
            for step in 0..8 {
                let point = Vec3::new(step as f32 * 0.25, 0.5, 0.0);
                black_box(Zones::evaluate_3d(&world, black_box(point), ZoneLayerMask::ALL, &fog_3d, base()).unwrap());
            }
        });
    });
    let mut world = crowded_world_2d();
    Zones::prepare(&mut world);
    let fog_2d = binding::<Fog>(&world);
    criterion_case!(group, "zone.evaluate-256.2d", |bencher| {
        bencher.iter(|| {
            for step in 0..8 {
                let point = Vec2::new(step as f32 * 0.25, 0.5);
                black_box(Zones::evaluate_2d(&world, black_box(point), ZoneLayerMask::ALL, &fog_2d, base()).unwrap());
            }
        });
    });
}

fn binding<T: ZoneOverride>(world: &World) -> ZoneType<T> {
    world
        .resource::<ZoneOverrideRegistry>()
        .bind(&T::schema().type_name)
        .unwrap()
        .try_into()
        .unwrap()
}
