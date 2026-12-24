use super::*;
use acacia_app::SortLayer;
use acacia_core::AssetId;
use acacia_loader::Handle;

use crate::sprite_asset::Sprite;

#[test]
fn a_node_with_the_sprite_components_can_be_cloned() {
    let mut app = App::new();
    app.add_plugin(SpritePlugin);
    let world = &mut app.world;

    let source = world.spawn();
    world.add_component(source, Transform2D::default());
    world.add_component(source, WorldTransform2D::default());
    world.add_component(source, Camera2D::default());
    world.add_component(source, YSort);
    world.add_component(source, IsometricSort);
    world.add_component(source, ParallaxLayer::default());
    world.add_component(source, ParallaxOffset::default());
    let sprite_id = AssetId::new();
    let sprite = Handle::<Sprite>::new(sprite_id);
    world.add_component(source, SpriteRenderer::new(sprite).with_sort_layer(SortLayer::new(3)));

    assert_eq!(world.recursive_clone_blocker(source), None);
    let cloned = world
        .clone_entity_recursive(source, None)
        .expect("a node with only clonable components clones");

    let renderer = world
        .get_component::<SpriteRenderer>(cloned)
        .expect("clone keeps the renderer");
    assert_eq!(renderer.sprite.id(), sprite_id);
    assert_eq!(renderer.sort_layer, SortLayer::new(3));
}
