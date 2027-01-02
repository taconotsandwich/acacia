use acacia_audio_spatial::spatial::occlusion::AudioOcclusion;
use acacia_ecs::World;

use super::*;

const THIN: AudioOcclusion = AudioOcclusion {
    occlusion: 0.5,
    obstruction: 0.0,
};
const THICK: AudioOcclusion = AudioOcclusion {
    occlusion: 0.75,
    obstruction: 0.5,
};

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
    assert_eq!(through_surfaces(vec![wall], None, |_| THIN), Some(THIN));
}

#[test]
fn two_surfaces_accumulate() {
    let [thin, thick] = entities();
    let total = through_surfaces(
        vec![thin, thick],
        None,
        |entity| {
            if entity == thin { THIN } else { THICK }
        },
    );
    assert_eq!(
        total,
        Some(AudioOcclusion {
            occlusion: 0.875,
            obstruction: 0.5,
        })
    );
}

#[test]
fn an_entity_counts_once_for_all_its_faces() {
    let [wall] = entities();
    let total = through_surfaces(vec![wall, wall, wall], None, |_| THIN);
    assert_eq!(total, Some(THIN));
}

#[test]
fn the_listener_collider_does_not_count() {
    let [listener, wall] = entities();
    let total = through_surfaces(vec![listener], Some(listener), |_| THICK);
    assert_eq!(total, None);
    let total = through_surfaces(vec![listener, wall], Some(listener), |entity| {
        assert_eq!(entity, wall);
        THIN
    });
    assert_eq!(total, Some(THIN));
}

#[cfg(feature = "physics-2d")]
#[test]
fn a_2d_ray_runs_a_unit_direction_from_the_listener_to_the_source() {
    let ray = GeometryRay {
        source: glam::Vec3::new(4.0, 6.0, 9.0),
        listener: glam::Vec3::new(1.0, 2.0, -3.0),
        listener_index: 0,
        source_entity: None,
        options: acacia_audio_spatial::geometry::AudioGeometryOcclusion {
            dimension: AudioGeometryDimension::TwoD,
            layer_mask: acacia_ecs::PhysicsLayerMask::DEFAULT,
            ..Default::default()
        },
    };

    let (origin, direction, distance, _) = ray_2d(&ray).unwrap();

    assert_eq!(origin, glam::Vec2::new(1.0, 2.0));
    assert_eq!(direction, glam::Vec2::new(0.6, 0.8));
    assert_eq!(distance, 5.0);
}
