use super::*;
use crate::effect::SortMode;

fn rank(depth: Option<f32>) -> DrawRank {
    DrawRank {
        sorting_order: 0,
        depth,
    }
}

fn order(entries: &mut [(EmitterKey, DrawRank)]) {
    entries.sort_by(|a, b| compare_draws(*a, *b));
}

fn keys(entries: &[(EmitterKey, DrawRank)]) -> Vec<EmitterKey> {
    entries.iter().map(|(key, _)| *key).collect()
}

#[test]
fn unsorted_emitters_draw_first_in_a_stable_key_order() {
    let a = EmitterKey::three_d(Entity::new(4, 0));
    let b = EmitterKey::three_d(Entity::new(1, 0));
    let c = EmitterKey::three_d_sub(Entity::new(1, 0), 0);
    let mut first = vec![(a, rank(None)), (c, rank(None)), (b, rank(None))];
    let mut second = vec![(b, rank(None)), (a, rank(None)), (c, rank(None))];
    order(&mut first);
    order(&mut second);
    assert_eq!(first, second, "the order never depends on the input order");
    assert_eq!(keys(&first), vec![b, c, a]);
}

#[test]
fn sorted_emitters_draw_back_to_front_after_the_unsorted_ones() {
    let near = EmitterKey::three_d(Entity::new(1, 0));
    let far = EmitterKey::three_d(Entity::new(2, 0));
    let unsorted = EmitterKey::three_d(Entity::new(3, 0));
    let mut entries = vec![
        (near, rank(Some(1.0))),
        (unsorted, rank(None)),
        (far, rank(Some(25.0))),
    ];
    order(&mut entries);
    assert_eq!(keys(&entries), vec![unsorted, far, near]);
}

#[test]
fn equal_depths_fall_back_to_the_key_order() {
    let a = EmitterKey::three_d(Entity::new(9, 0));
    let b = EmitterKey::three_d(Entity::new(2, 0));
    let mut entries = vec![(a, rank(Some(4.0))), (b, rank(Some(4.0)))];
    order(&mut entries);
    assert_eq!(entries[0].0, b);
}

#[test]
fn sorting_order_decides_before_distance() {
    // A far emitter with a higher sorting order still draws after (on top of)
    // a nearer one, and an unsorted emitter with a lower order draws first.
    let near = EmitterKey::three_d(Entity::new(1, 0));
    let far_on_top = EmitterKey::three_d(Entity::new(2, 0));
    let background = EmitterKey::three_d(Entity::new(3, 0));
    let mut entries = vec![
        (
            far_on_top,
            DrawRank {
                sorting_order: 1,
                depth: Some(100.0),
            },
        ),
        (near, rank(Some(1.0))),
        (
            background,
            DrawRank {
                sorting_order: -1,
                depth: None,
            },
        ),
    ];
    order(&mut entries);
    assert_eq!(keys(&entries), vec![background, near, far_on_top]);
}

#[test]
fn only_sorting_effects_carry_a_sort_depth() {
    let emitter = Vec3::new(0.0, 0.0, 3.0);
    let camera = Vec3::ZERO;
    assert_eq!(emitter_sort_depth(SortMode::None, emitter, camera), None);
    for sort in [
        SortMode::ByDistance,
        SortMode::OldestFirst,
        SortMode::YoungestFirst,
    ] {
        assert_eq!(emitter_sort_depth(sort, emitter, camera), Some(9.0));
    }
}

#[test]
fn emitters_follow_the_camera_culling_mask() {
    let mut world = World::new();
    world.register_component::<acacia_ecs::RenderLayers>("RenderLayers");
    let plain = world.spawn();
    let layered = world.spawn();
    world.add_component(layered, acacia_ecs::RenderLayers(1 << 3));

    // No RenderLayers component: the default layer (bit 0).
    assert!(emitter_on_camera_layers(&world, plain, u32::MAX));
    assert!(emitter_on_camera_layers(&world, plain, 1));
    assert!(!emitter_on_camera_layers(&world, plain, 1 << 3));

    assert!(emitter_on_camera_layers(&world, layered, 1 << 3));
    assert!(!emitter_on_camera_layers(&world, layered, 1));
}
