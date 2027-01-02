use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::EntityBits;

#[test]
fn every_copy_of_a_repeating_layer_sorts_by_its_sort_layer_around_a_sprite() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.register_component::<ParallaxPhase>("ParallaxPhase");
    world.register_component::<RenderLayers>("RenderLayers");
    world.register_component::<YSort>("YSort");
    world.register_component::<IsometricSort>("IsometricSort");
    world.insert_resource(ScreenSize::new(200, 100));
    world.insert_resource(PixelsPerUnit::new(1.0));
    world.insert_resource(ParallaxOffsetScratch::default());

    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, make_global(Vec2::ZERO));

    // The backdrop's order is the highest and the actor's the lowest, so
    // only the sort layer can put the backdrop behind the actor.
    let backdrop = world.spawn();
    world.add_component(
        backdrop,
        crate::engine::sprite_renderer_from_handle(make_loaded_sprite(Vec2::new(100.0, 50.0), Vec2::splat(0.5)))
            .with_sort_order(SortOrder::new(i16::MAX)),
    );
    world.add_component(backdrop, make_global(Vec2::ZERO));
    world.add_component(
        backdrop,
        ParallaxLayer::default()
            .with_scroll_factor(Vector2::splat(0.5))
            .unwrap()
            .with_repeat_size(Vector2::new(100.0, 0.0))
            .unwrap(),
    );
    let actor = world.spawn();
    world.add_component(
        actor,
        crate::engine::sprite_renderer_from_handle(make_loaded_sprite(Vec2::splat(10.0), Vec2::splat(0.5)))
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(i16::MIN)),
    );
    world.add_component(actor, make_global(Vec2::ZERO));

    let mut table = crate::gpu_table::SpriteGpuTable::new();
    let mut atlases = crate::atlas_index::SpriteAtlasIndex::new();
    let mut normals = crate::atlas_index::SpriteNormalIndex::new();

    // Viewport [-100, 100] over a centred 100-unit backdrop repeating every
    // 100 units: three copies, drawn first behind and then in front.
    for (layer, expected) in [
        (SortLayer::new(0), [backdrop, backdrop, backdrop, actor]),
        (SortLayer::new(2), [actor, backdrop, backdrop, backdrop]),
    ] {
        world
            .get_component_mut::<SpriteRenderer>(backdrop)
            .unwrap()
            .set_sort_layer(layer);
        parallax_offset_system(&mut world);

        let drawn: Vec<Entity> = crate::collect_sprites(&world)
            .sprites
            .iter()
            .map(|sprite| sprite.entity)
            .collect();
        assert_eq!(drawn, expected, "draw order with the backdrop in layer {layer:?}");

        table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
        let copy_layers: Vec<u32> = table
            .records()
            .iter()
            .filter(|record| record.layer_mask != 0 && record.entity_index == backdrop.index())
            .map(|record| record.sort_meta & 0xFF)
            .collect();
        assert_eq!(copy_layers, vec![u32::from(layer.index()); 3]);
    }
}
