use super::*;
use acacia_core::Vector2;

/// Whether a world with `layer` can start over.
fn starts_over(layer: ParallaxLayer) -> bool {
    let mut world = World::new();
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    let entity = world.spawn();
    world.add_component(entity, layer);
    SpriteAssets.start_over(&mut world)
}

#[test]
fn only_a_load_restarts_a_layer_that_scrolls_by_itself() {
    assert!(starts_over(ParallaxLayer::default()));
    let scrolling = ParallaxLayer::default().with_autoscroll(Vector2::UNIT_X).unwrap();
    assert!(!starts_over(scrolling));
}
