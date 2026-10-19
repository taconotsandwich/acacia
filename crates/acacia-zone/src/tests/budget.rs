use std::hint::black_box;
use std::time::{Duration, Instant};

use acacia_ecs::GlobalTransform2D;
use glam::Vec2;

use super::*;
use crate::{Zone2D, ZoneShape2D};

const ZONES: usize = 256;
const BUDGET: Duration = Duration::from_micros(50);

/// 256 zones that all reach the query point, each with its own loaded
/// profile: every zone passes the layer, distance and profile checks and
/// blends every parameter, which is the most work an evaluation can do.
fn crowded_world() -> World {
    let mut world = world();
    for index in 0..ZONES {
        let shape = [ZoneShape3D::Global, ZoneShape3D::Box, ZoneShape3D::Sphere][index % 3];
        let offset = index as f32 / ZONES as f32;
        let zone = Zone3D {
            shape,
            box_size: Vec3::splat(8.0),
            sphere_radius: 2.0,
            priority: (index * 7 % 13) as i32 - 6,
            blend_distance: 4.0,
            weight: 0.5 + offset * 0.5,
            ..zone(shape, ZoneProfile::new().with(fog(offset)))
        };
        let position = Vec3::new(offset * 3.0, -offset, offset * 2.0);
        spawn(&mut world, zone, Some(transform(position)));
    }
    world
}

/// The 2D counterpart of [`crowded_world`]: 256 global, rect and circle
/// zones that all reach the 2D query point.
fn crowded_world_2d() -> World {
    let mut world = world();
    for index in 0..ZONES {
        let shape = [ZoneShape2D::Global, ZoneShape2D::Rect, ZoneShape2D::Circle][index % 3];
        let offset = index as f32 / ZONES as f32;
        let zone = Zone2D {
            shape,
            rect_size: Vec2::splat(8.0),
            circle_radius: 2.0,
            priority: (index * 7 % 13) as i32 - 6,
            blend_distance: 4.0,
            weight: 0.5 + offset * 0.5,
            profile: loaded(ZoneProfile::new().with(fog(offset))),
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

/// Time `evaluate` over warmed-up batches, print the result under `label`
/// and check the mean against the budget.
fn measure(label: &str, evaluate: impl Fn(u32)) {
    for step in 0..2_000 {
        evaluate(step);
    }

    const BATCHES: u32 = 10;
    const PER_BATCH: u32 = 2_000;
    let mut total = Duration::ZERO;
    let mut best = Duration::MAX;
    for _ in 0..BATCHES {
        let start = Instant::now();
        for step in 0..PER_BATCH {
            evaluate(step);
        }
        let elapsed = start.elapsed();
        total += elapsed;
        best = best.min(elapsed / PER_BATCH);
    }
    let mean = total / (BATCHES * PER_BATCH);
    println!(
        "{label}, {ZONES} zones: mean {:.2} us, best batch {:.2} us, over {} evaluations",
        mean.as_secs_f64() * 1.0e6,
        best.as_secs_f64() * 1.0e6,
        BATCHES * PER_BATCH,
    );
    assert!(mean < BUDGET, "mean {mean:?} exceeds the {BUDGET:?} budget");
}

#[test]
#[ignore = "real-time acceptance: run with --release on the build host without competing builds"]
fn evaluating_256_zones_fits_the_budget() {
    let world = crowded_world();
    measure("zone evaluation", |step| {
        let point = Vec3::new((step % 8) as f32 * 0.25, 0.5, 0.0);
        black_box(Zones::evaluate(&world, black_box(point), u32::MAX, base()));
    });
}

#[test]
#[ignore = "real-time acceptance: run with --release on the build host without competing builds"]
fn evaluating_256_2d_zones_fits_the_budget() {
    let world = crowded_world_2d();
    measure("2D zone evaluation", |step| {
        let point = Vec2::new((step % 8) as f32 * 0.25, 0.5);
        black_box(Zones::evaluate_2d(
            &world,
            black_box(point),
            u32::MAX,
            base(),
        ));
    });
}

#[test]
fn every_zone_in_the_budget_world_reaches_the_query_point() {
    let world = crowded_world();
    let mut reached = 0;
    world.query_each::<(&Zone3D, Option<&GlobalTransform3D>), acacia_ecs::Active, ()>(
        |(zone, transform)| {
            let distance = zone.distance(Vec3::new(1.75, 0.5, 0.0), transform).unwrap();
            if zone.blend_factor(distance) > 0.0 {
                reached += 1;
            }
        },
    );
    assert_eq!(reached, ZONES);
}

#[test]
fn every_zone_in_the_2d_budget_world_reaches_the_query_point() {
    let world = crowded_world_2d();
    let mut reached = 0;
    world.query_each::<(&Zone2D, Option<&GlobalTransform2D>), acacia_ecs::Active, ()>(
        |(zone, transform)| {
            let distance = zone.distance(Vec2::new(1.75, 0.5), transform).unwrap();
            if zone.blend_factor(distance) > 0.0 {
                reached += 1;
            }
        },
    );
    assert_eq!(reached, ZONES);
}
