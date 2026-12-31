use acacia_core::AssetId;
use acacia_loader::Handle;

use super::*;

/// Whether a world with `component` can start over.
fn starts_over<C: acacia_ecs::Component>(component: C) -> bool {
    let mut world = World::new();
    world.register_component::<C>("Component");
    let entity = world.spawn();
    world.add_component(entity, component);
    TileAssets.start_over(&mut world)
}

#[test]
fn only_a_load_restarts_tile_playback() {
    assert!(TileAssets.start_over(&mut World::new()));
    assert!(!starts_over(TilemapAnimator::new(Handle::new(AssetId::NIL))));
}
