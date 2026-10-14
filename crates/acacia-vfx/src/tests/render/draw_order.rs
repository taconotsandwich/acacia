use super::*;
use crate::effect::SortMode;

#[test]
fn unsorted_emitters_draw_first_in_a_stable_key_order() {
    let a = EmitterKey::three_d(Entity::new(4, 0));
    let b = EmitterKey::three_d(Entity::new(1, 0));
    let c = EmitterKey::three_d_sub(Entity::new(1, 0), 0);
    let mut first = vec![(a, None), (c, None), (b, None)];
    let mut second = vec![(b, None), (a, None), (c, None)];
    emitter_draw_order(&mut first);
    emitter_draw_order(&mut second);
    assert_eq!(first, second, "the order never depends on the input order");
    assert_eq!(first, vec![(b, None), (c, None), (a, None)]);
}

#[test]
fn sorted_emitters_draw_back_to_front_after_the_unsorted_ones() {
    let near = EmitterKey::three_d(Entity::new(1, 0));
    let far = EmitterKey::three_d(Entity::new(2, 0));
    let unsorted = EmitterKey::three_d(Entity::new(3, 0));
    let mut entries = vec![(near, Some(1.0)), (unsorted, None), (far, Some(25.0))];
    emitter_draw_order(&mut entries);
    let keys: Vec<EmitterKey> = entries.into_iter().map(|(key, _)| key).collect();
    assert_eq!(keys, vec![unsorted, far, near]);
}

#[test]
fn equal_depths_fall_back_to_the_key_order() {
    let a = EmitterKey::three_d(Entity::new(9, 0));
    let b = EmitterKey::three_d(Entity::new(2, 0));
    let mut entries = vec![(a, Some(4.0)), (b, Some(4.0))];
    emitter_draw_order(&mut entries);
    assert_eq!(entries[0].0, b);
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
