use acacia_audio_spatial::spatial::occlusion::OcclusionParams;
use acacia_ecs::World;

use super::*;

const THIN: OcclusionParams = OcclusionParams {
    occlusion: 0.5,
    obstruction: 0.0,
};
const THICK: OcclusionParams = OcclusionParams {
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
        Some(OcclusionParams {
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
