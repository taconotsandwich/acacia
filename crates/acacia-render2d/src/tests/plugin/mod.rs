use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::AssetId;
use acacia_loader::Handle;

use crate::sorting_group::SortingGroup;
use crate::sprite_asset::Sprite;
use crate::sprite_mask::{SpriteMask, SpriteMaskInteraction};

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
    world.add_component(
        source,
        SortingGroup::new()
            .with_sort_layer(SortLayer::new(2))
            .with_sort_order(SortOrder::new(-7)),
    );
    let sprite_id = AssetId::new();
    let sprite = Handle::<Sprite>::new(sprite_id);
    world.add_component(
        source,
        crate::engine::sprite_mask_from_handle(sprite.clone())
            .with_alpha_cutoff(0.25)
            .expect("valid alpha cutoff")
            .with_is_custom_range_active(true),
    );
    world.add_component(
        source,
        crate::engine::sprite_renderer_from_handle(sprite)
            .with_sort_layer(SortLayer::new(3))
            .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask),
    );

    assert_eq!(world.recursive_clone_blocker(source), None);
    let cloned = world
        .clone_entity_recursive(source, None)
        .expect("a node with only clonable components clones");

    let renderer = world
        .get_component::<SpriteRenderer>(cloned)
        .expect("clone keeps the renderer");
    assert_eq!(renderer.sprite.id(), sprite_id);
    assert_eq!(renderer.sort_layer, SortLayer::new(3));
    assert_eq!(renderer.mask_interaction(), SpriteMaskInteraction::VisibleInsideMask);

    let group = world
        .get_component::<SortingGroup>(cloned)
        .expect("clone keeps the sorting group");
    assert_eq!(group.sort_layer(), SortLayer::new(2));
    assert_eq!(group.sort_order(), SortOrder::new(-7));

    let mask = world
        .get_component::<SpriteMask>(cloned)
        .expect("clone keeps the sprite mask");
    assert_eq!(mask.sprite().id(), sprite_id);
    assert_eq!(mask.alpha_cutoff(), 0.25);
    assert!(mask.is_custom_range_active());
}
