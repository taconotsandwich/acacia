use acacia_ecs::{GlobalTransform2D, GlobalTransform3D};
use glam::{Vec2, Vec3};

use crate as zone_api;
use crate::{Zone2D, Zone3D};

#[allow(
    dead_code,
    reason = "benchmark functions share the untimed correctness fixtures"
)]
#[path = "../../benches/support/zone.rs"]
mod workload;

use workload::{ZONES, crowded_world, crowded_world_2d};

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
