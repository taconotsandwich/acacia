use acacia_core::Vector2;
use acacia_core::engine::EntityBits;
use acacia_core::engine::script_slice;
use glam::{Vec2, Vec3};

use super::*;
use crate::WaterKind;

fn entity(index: u32) -> Entity {
    Entity::new(index, 0)
}

fn lake(footprint: Vec2) -> WaterSurface {
    WaterSurface {
        kind: WaterKind::Lake,
        footprint: footprint.to_script(),
        ..WaterSurface::default()
    }
}

/// The waves `surface` raises by themselves, at `time`.
fn alone(surface: &WaterSurface, time: f64) -> SurfaceWaves {
    let mut waves = SurfaceWaves::new(&surface.wave_spectrum(), surface.choppiness, u64::from(surface.seed));
    waves.advance_to(time);
    waves
}

#[test]
fn a_world_without_water_has_no_surface_anywhere() {
    let surfaces = Water::default();
    assert!(surfaces.is_empty());
    assert_eq!(surfaces.len(), 0);
    assert_eq!(surfaces.try_sample(Vector3::ZERO), None);
}

#[test]
fn the_waves_are_laid_out_from_the_surface_and_rest_at_its_height() {
    let ocean = WaterSurface::default();
    let origin = Vec3::new(40.0, 5.0, -12.0);
    let mut surfaces = Water::default();
    surfaces.place([(entity(1), &ocean, origin)], 2.5);

    let waves = alone(&ocean, 2.5);
    for offset in [Vec2::ZERO, Vec2::new(13.0, -7.0), Vec2::new(-250.0, 90.0)] {
        let position = Vec3::new(origin.x + offset.x, -40.0, origin.z + offset.y);
        assert_eq!(
            surfaces.try_sample(position.to_script()),
            Some(waves.sample(5.0, offset.to_script()))
        );
    }
    assert_eq!(surfaces.time(), 2.5);
    assert_eq!(surfaces.len(), 1);
}

#[test]
fn a_lake_holds_water_only_over_its_footprint() {
    let water = lake(Vec2::new(20.0, 8.0));
    let mut surfaces = Water::default();
    surfaces.place([(entity(1), &water, Vec3::new(100.0, 30.0, 0.0))], 0.0);

    assert!(surfaces.try_sample(Vector3::new(109.0, 30.0, 3.0)).is_some());
    assert_eq!(surfaces.try_sample(Vector3::new(111.0, 30.0, 0.0)), None);
    assert_eq!(surfaces.try_sample(Vector3::new(100.0, 30.0, -4.5)), None);
}

#[test]
fn where_surfaces_overlap_the_nearest_answers() {
    let ocean = WaterSurface::default();
    let calm_lake = WaterSurface {
        wind_speed: 0.0,
        ..lake(Vec2::splat(50.0))
    };
    let mut surfaces = Water::default();
    surfaces.place(
        [
            (entity(1), &ocean, Vec3::ZERO),
            (entity(2), &calm_lake, Vec3::new(0.0, 80.0, 0.0)),
        ],
        1.0,
    );
    assert_eq!(surfaces.len(), 2);

    let near_the_lake = surfaces.try_sample(Vector3::new(3.0, 78.0, 3.0)).unwrap();
    assert!((near_the_lake.height - 80.0).abs() < 1.0e-3);
    let near_the_sea = surfaces.try_sample(Vector3::new(3.0, 2.0, 3.0)).unwrap();
    assert!(near_the_sea.height.abs() < 10.0);
    let beyond_the_lake = surfaces.try_sample(Vector3::new(30.0, 78.0, 0.0)).unwrap();
    assert!(beyond_the_lake.height.abs() < 10.0);
}

#[test]
fn placing_again_moves_the_waves_and_follows_every_edit() {
    let ocean = WaterSurface::default();
    let mut surfaces = Water::default();
    surfaces.place([(entity(1), &ocean, Vec3::ZERO)], 1.0);
    let position = Vec3::new(6.0, 0.0, 9.0);
    let before = surfaces.try_sample(position.to_script()).unwrap();

    surfaces.place([(entity(1), &ocean, Vec3::ZERO)], 1.5);
    assert_ne!(surfaces.try_sample(position.to_script()).unwrap().height, before.height);

    let redrawn = WaterSurface {
        seed: 7,
        ..ocean.clone()
    };
    surfaces.place([(entity(1), &redrawn, Vec3::ZERO)], 1.0);
    let expected = alone(&redrawn, 1.0).sample(0.0, Vector2::new(6.0, 9.0));
    assert_eq!(surfaces.try_sample(position.to_script()), Some(expected));

    let raised = Vec3::new(0.0, 3.0, 0.0);
    surfaces.place([(entity(1), &redrawn, raised)], 1.0);
    let lifted = surfaces.try_sample(position.to_script()).unwrap();
    assert_eq!(lifted.height, expected.height + 3.0);

    surfaces.place([], 1.0);
    assert!(surfaces.is_empty());
    assert_eq!(surfaces.try_sample(position.to_script()), None);
}

#[test]
fn a_batch_answers_each_position_in_order_and_counts_the_wet_ones() {
    let calm = WaterSurface {
        wind_speed: 0.0,
        ..lake(Vec2::splat(10.0))
    };
    let mut surfaces = Water::default();
    surfaces.place([(entity(1), &calm, Vec3::Y * 3.0)], 0.0);
    let positions = [Vec3::ZERO, Vec3::X * 20.0, Vec3::ONE];

    let samples: Vec<_> = surfaces.sample_many(script_slice(&positions)).collect();
    assert_eq!(samples.len(), 3);
    assert_eq!(samples[0].unwrap().height, 3.0);
    assert_eq!(samples[1], None);
    assert_eq!(samples[2].unwrap().height, 3.0);
    assert_eq!(surfaces.sample_many(&[]).count(), 0);

    let mut into = vec![None];
    assert_eq!(surfaces.sample_many_into(script_slice(&positions), &mut into), 2);
    assert_eq!(into[0], None);
    assert_eq!(into[1..], samples[..]);
    assert_eq!(surfaces.sample_many_into(&[(Vec3::X * 20.0).to_script()], &mut into), 0);
    assert_eq!(into.len(), 5);
    assert_eq!(into[4], None);
}
