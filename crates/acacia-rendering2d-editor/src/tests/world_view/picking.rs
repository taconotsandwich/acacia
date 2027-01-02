use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{AssetId, FilterMode, Rect, TextureColorSpace, TextureWrapMode, Vector2};
use acacia_ecs::{Transform2D, World, WorldTransform2D};
use acacia_loader::Handle;
use acacia_render2d::{PivotMode, Sprite, SpriteDrawMode, SpriteRenderer};
use glam::{Vec2, Vec4};
use uuid::Uuid;

use super::{pick_2d_in, sprite_at_in, sprite_corners_in};

fn make_loaded_sprite(pixels_per_unit: f32, border: Option<Vec4>) -> Handle<Sprite> {
    let atlas_id = AssetId::from_uuid(Uuid::from_u128(0xA71A_5001));
    let atlas_handle = Handle::from_loaded(
        atlas_id,
        Arc::new(acacia_render2d::engine::texture_atlas_from_data(
            acacia_render2d::engine::TextureAtlasData {
                key: "test://atlas".to_string(),
                width: 32,
                height: 32,
                ..Default::default()
            },
        )),
    );
    let sprite_id = AssetId::from_uuid(Uuid::from_u128(0x5B21_7E01));
    let sprite = acacia_render2d::engine::sprite_from_data(acacia_render2d::engine::SpriteData {
        atlas: atlas_handle,
        rect: Rect::new(0.0, 0.0, 16.0, 16.0),
        trim_rect: None,
        pivot: Vec2::splat(0.5),
        pixels_per_unit,
        border,
        mesh: None,
        physics_shape: None,
        normal_map: None,
        color_space: TextureColorSpace::Srgb,
        premultiplied: true,
        filter: FilterMode::Nearest,
        wrap: TextureWrapMode::Clamp,
    });
    Handle::from_loaded(sprite_id, Arc::new(sprite))
}

#[test]
fn sliced_and_tiled_sprites_pick_and_frame_drawn_outer_bounds() {
    let mut world = World::new();
    let sprite = make_loaded_sprite(16.0, Some(Vec4::splat(4.0)));

    // Natural size is 16 px / 16 PPU = (1.0, 1.0), centered at its entity position.
    // Sliced sprite at (0, 0) is sized to (6.0, 4.0) -> spans [-3.0..3.0] x [-2.0..2.0].
    let sliced = world.spawn();
    world.insert(
        sliced,
        acacia_render2d::engine::sprite_renderer_from_handle(sprite.clone())
            .with_draw_mode(SpriteDrawMode::Sliced)
            .with_size(Vector2::new(6.0, 4.0))
            .expect("valid sliced size"),
    );
    world.insert(sliced, Transform2D::identity().to_world());

    // Tiled sprite at (30, 0) with bottom-left pivot (0, 0) is sized to (20.0, 3.0)
    // -> spans [30.0..50.0] x [0.0..3.0].
    let tiled = world.spawn();
    world.insert(
        tiled,
        acacia_render2d::engine::sprite_renderer_from_handle(sprite)
            .with_draw_mode(SpriteDrawMode::Tiled)
            .with_size(Vector2::new(20.0, 3.0))
            .expect("valid tiled size")
            .with_pivot_mode(PivotMode::Override(Vector2::ZERO)),
    );
    world.insert::<WorldTransform2D>(
        tiled,
        Transform2D::identity()
            .with_local_position(Vector2::new(30.0, 0.0))
            .to_world(),
    );

    let mut entity_to_node = HashMap::new();
    entity_to_node.insert(sliced, "node-sliced".to_string());
    entity_to_node.insert(tiled, "node-tiled".to_string());

    // Sliced outer edge (2.95, 1.95) is well outside natural [-0.5..0.5]^2, inside [-3..3]x[-2..2].
    assert_eq!(
        sprite_at_in(&world, &entity_to_node, Vec2::new(2.95, 1.95)),
        Some(sliced),
        "Sliced sprite must pick near its drawn outer edge (2.95, 1.95)"
    );
    assert_eq!(
        pick_2d_in(&world, &entity_to_node, Vec2::new(-2.95, -1.95)).map(|(_, e)| e),
        Some(sliced),
        "Sliced sprite must pick via pick_2d near (-2.95, -1.95)"
    );
    assert_eq!(
        sprite_at_in(&world, &entity_to_node, Vec2::new(3.1, 0.0)),
        None,
        "Point outside Sliced drawn bounds must miss"
    );
    assert_eq!(
        sprite_corners_in(&world, sliced),
        Some([
            Vec2::new(-3.0, -2.0),
            Vec2::new(3.0, -2.0),
            Vec2::new(3.0, 2.0),
            Vec2::new(-3.0, 2.0),
        ]),
        "sprite_corners must frame the Sliced sprite's drawn (6, 4) box"
    );

    // Tiled outer edge (49.9, 2.9) is 19.9 units past natural width 1.0, inside [30..50]x[0..3].
    assert_eq!(
        sprite_at_in(&world, &entity_to_node, Vec2::new(49.9, 2.9)),
        Some(tiled),
        "Tiled sprite must pick near its 20-unit drawn outer edge (49.9, 2.9)"
    );
    assert_eq!(
        pick_2d_in(&world, &entity_to_node, Vec2::new(49.9, 2.9)).map(|(_, e)| e),
        Some(tiled),
        "Tiled sprite must pick via pick_2d near its 20-unit drawn outer edge"
    );
    assert_eq!(
        sprite_at_in(&world, &entity_to_node, Vec2::new(50.1, 1.5)),
        None,
        "Point beyond Tiled 20-unit outer edge must miss"
    );
    assert_eq!(
        sprite_corners_in(&world, tiled),
        Some([
            Vec2::new(30.0, 0.0),
            Vec2::new(50.0, 0.0),
            Vec2::new(50.0, 3.0),
            Vec2::new(30.0, 3.0),
        ]),
        "sprite_corners must frame the Tiled sprite's drawn (20, 3) box"
    );
}

#[test]
fn sorting_group_controls_2d_picking_order() {
    use acacia_app::SortOrder;
    use acacia_ecs::Parent;
    use acacia_render2d::SortingGroup;

    let mut world = World::new();
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<SortingGroup>("SortingGroup");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<Parent>("Parent");
    let sprite = make_loaded_sprite(16.0, None);

    // Ungrouped foreground sprite at order 2.
    let fg = world.spawn();
    world.insert(
        fg,
        acacia_render2d::engine::sprite_renderer_from_handle(sprite.clone()).with_sort_order(SortOrder::new(2)),
    );
    world.insert(fg, Transform2D::identity().to_world());

    // SortingGroup at order 1 with two overlapping children (orders 10 and 100).
    let group = world.spawn();
    world.insert(group, SortingGroup::new().with_sort_order(SortOrder::new(1)));
    world.insert(group, Transform2D::identity().to_world());

    let child_low = world.spawn();
    world.insert(child_low, Parent(group));
    world.insert(
        child_low,
        acacia_render2d::engine::sprite_renderer_from_handle(sprite.clone()).with_sort_order(SortOrder::new(10)),
    );
    world.insert(child_low, Transform2D::identity().to_world());

    let child_high = world.spawn();
    world.insert(child_high, Parent(group));
    world.insert(
        child_high,
        acacia_render2d::engine::sprite_renderer_from_handle(sprite).with_sort_order(SortOrder::new(100)),
    );
    world.insert(child_high, Transform2D::identity().to_world());

    let mut entity_to_node = HashMap::new();
    entity_to_node.insert(fg, "fg".to_string());
    entity_to_node.insert(child_low, "child-low".to_string());
    entity_to_node.insert(child_high, "child-high".to_string());

    // Group order 1 sorts behind ungrouped order 2 even though child_high has order 100.
    assert_eq!(sprite_at_in(&world, &entity_to_node, Vec2::ZERO), Some(fg));

    // Move group to order 5: now group beats fg, and child_high beats child_low within the group.
    world
        .get_component_mut::<SortingGroup>(group)
        .unwrap()
        .set_sort_order(SortOrder::new(5));
    assert_eq!(sprite_at_in(&world, &entity_to_node, Vec2::ZERO), Some(child_high));

    // Lower group back to order 1, then disable SortingGroup: child_high is now ungrouped (order 100) and wins.
    world
        .get_component_mut::<SortingGroup>(group)
        .unwrap()
        .set_sort_order(SortOrder::new(1));
    world.set_component_enabled::<SortingGroup>(group, false);
    assert_eq!(sprite_at_in(&world, &entity_to_node, Vec2::ZERO), Some(child_high));
}
