use acacia_core::Entity;
use acacia_ecs::World;
use glam::{Vec2, Vec3};

use crate::engine::Water;
use crate::{WaterKind, WaterSurface, WaterSurfaces};

#[test]
fn world_queries_preserve_batch_positions_and_missing_water() {
    let mut world = World::new();
    assert_eq!(Water::try_sample(&world, Vec3::ZERO), None);
    let surface = WaterSurface {
        kind: WaterKind::Lake,
        wind_speed: 0.0,
        footprint: Vec2::splat(10.0),
        ..WaterSurface::default()
    };
    let mut surfaces = WaterSurfaces::default();
    surfaces.place([(Entity::new(1, 0), &surface, Vec3::Y * 3.0)], 0.0);
    world.insert_resource(surfaces);
    let positions = [Vec3::ZERO, Vec3::X * 20.0, Vec3::ONE];
    let samples = Water::sample_many(&world, &positions);
    assert_eq!(samples.len(), 3);
    assert_eq!(samples[0].unwrap().height, 3.0);
    assert_eq!(samples[1], None);
    assert_eq!(samples[2].unwrap().height, 3.0);
    assert!(Water::sample_many(&world, &[]).is_empty());
}
