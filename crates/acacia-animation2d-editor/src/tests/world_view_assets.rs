use acacia_core::AssetId;
use acacia_loader::Handle;

use super::*;

/// Whether a world with `component` can start over.
fn starts_over<C: acacia_ecs::Component>(component: C) -> bool {
    let mut world = World::new();
    world.register_component::<C>("Component");
    let entity = world.spawn();
    world.add_component(entity, component);
    AnimationClipAssets.start_over(&mut world)
}

#[test]
fn only_a_load_restarts_playback() {
    assert!(AnimationClipAssets.start_over(&mut World::new()));
    assert!(!starts_over(acacia_animation2d::engine::animator_new(Handle::new(
        AssetId::NIL
    ))));
    assert!(!starts_over(acacia_animation2d::engine::animator_2d_new(Handle::new(
        AssetId::NIL
    ))));
    assert!(!starts_over(SkeletonRenderer::default()));
}
