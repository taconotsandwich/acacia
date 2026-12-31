use acacia_core::AssetId;
use acacia_loader::Handle;

use super::*;

/// Whether a world with `component` can start over.
fn starts_over<C: acacia_ecs::Component>(component: C) -> bool {
    let mut world = World::new();
    world.register_component::<C>("Component");
    let entity = world.spawn();
    world.add_component(entity, component);
    AnimationHydration.start_over(&mut world)
}

#[test]
fn only_a_load_restarts_playback() {
    assert!(AnimationHydration.start_over(&mut World::new()));
    let animator = acacia_animation3d::engine::animator_from_graph_handle(Handle::new(AssetId::NIL));
    assert!(!starts_over(animator));
    let skin = SkinRef {
        skin: Handle::new(AssetId::NIL),
    };
    assert!(!starts_over(skin));
}
