use acacia_audio_spatial::spatial::occlusion::AudioOcclusion;
use acacia_ecs::World;

use super::*;

fn thin() -> AudioOcclusion {
    AudioOcclusion::default().with_occlusion(0.5).with_obstruction(0.0)
}
fn thick() -> AudioOcclusion {
    AudioOcclusion::default().with_occlusion(0.75).with_obstruction(0.5)
}

fn entities<const N: usize>() -> [Entity; N] {
    let mut world = World::new();
    std::array::from_fn(|_| world.spawn())
}

#[test]
fn a_clear_ray_has_no_loss() {
    let total = through_surfaces(Vec::new(), None, |_| panic!("nothing crossed"));
    assert_eq!(total, None);
}

#[test]
fn one_surface_costs_its_own_loss() {
    let [wall] = entities();
    assert_eq!(through_surfaces(vec![wall], None, |_| thin()), Some(thin()));
}

#[test]
fn two_surfaces_accumulate() {
    let [light, heavy] = entities();
    let total = through_surfaces(
        vec![light, heavy],
        None,
        |entity| {
            if entity == light { thin() } else { thick() }
        },
    );
    assert_eq!(
        total,
        Some(AudioOcclusion::default().with_occlusion(0.875).with_obstruction(0.5))
    );
}

#[test]
fn an_entity_counts_once_for_all_its_faces() {
    let [wall] = entities();
    let total = through_surfaces(vec![wall, wall, wall], None, |_| thin());
    assert_eq!(total, Some(thin()));
}

#[test]
fn the_listener_collider_does_not_count() {
    let [listener, wall] = entities();
    let total = through_surfaces(vec![listener], Some(listener), |_| thick());
    assert_eq!(total, None);
    let total = through_surfaces(vec![listener, wall], Some(listener), |entity| {
        assert_eq!(entity, wall);
        thin()
    });
    assert_eq!(total, Some(thin()));
}

#[cfg(feature = "physics-2d")]
#[test]
fn a_2d_ray_runs_a_unit_direction_from_the_listener_to_the_source() {
    let ray = GeometryRay {
        source: glam::Vec3::new(4.0, 6.0, 9.0),
        listener: glam::Vec3::new(1.0, 2.0, -3.0),
        listener_index: 0,
        source_entity: None,
        options: acacia_audio_spatial::geometry::AudioGeometryOcclusion::default()
            .with_dimension(AudioGeometryDimension::TwoD)
            .with_layer_mask(acacia_ecs::PhysicsLayerMask::DEFAULT),
    };

    let (origin, direction, distance, _) = ray_2d(&ray).unwrap();

    assert_eq!(origin, glam::Vec2::new(1.0, 2.0));
    assert_eq!(direction, glam::Vec2::new(0.6, 0.8));
    assert_eq!(distance, 5.0);
}
