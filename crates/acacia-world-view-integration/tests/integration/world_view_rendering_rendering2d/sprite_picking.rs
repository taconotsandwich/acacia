use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Vector2};
use acacia_editor_test_support::rendering2d_fixtures::loaded_atlas_2d;
use acacia_editor_test_support::rendering2d_fixtures::loaded_sprite_2d;
use acacia_editor_test_support::rendering2d_fixtures::unloaded_sprite_2d;
use acacia_loader::Handle;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::canvas_picking::world_to_pixel;
use acacia_rendering_editor::viewport::test_support::runtime_ui::spawn_sprite_node;
use acacia_rendering_editor::viewport::test_support::sprite_picking::centered_sprite;
use acacia_rendering_editor::viewport::test_support::sprite_picking::pick_overlapping;
use glam::Vec2;

#[test]
fn pick_2d_sprite_center_returns_node() {
    crate::initialize_editor_registry();
    // 64px sprite, ppu 100 -> 0.64 world units, camera at origin. The center
    // pixel maps to world origin, which sits inside the centered sprite.
    let mut r = ViewportRenderer::new(256, 256);
    let renderer =
        acacia_render2d::engine::sprite_renderer_from_handle(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, renderer);
    r.configure_editor_camera_2d();

    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("sprite"));
}

#[test]
fn pick_2d_sprite_misses_outside_bounds() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    let renderer =
        acacia_render2d::engine::sprite_renderer_from_handle(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, renderer);
    r.configure_editor_camera_2d();

    // Top-left corner pixel is far outside the small centered sprite.
    assert_eq!(r.pick_node_at(2.0, 2.0), None);
}

#[test]
fn pick_2d_skips_a_sprite_inactive_in_the_hierarchy() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    let renderer =
        acacia_render2d::engine::sprite_renderer_from_handle(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    let entity = spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, renderer);
    r.app.world.set_active(entity, false);
    r.configure_editor_camera_2d();

    assert_eq!(r.pick_node_at(128.0, 128.0), None);
}

#[test]
fn pick_2d_rotated_sprite_hits_inside_obb_and_misses_axis_aligned_corner() {
    crate::initialize_editor_registry();
    // A tall sprite (16x128 px) rotated 90 deg becomes wide. A point that
    // would be inside the unrotated box (above center, along local +Y) ends
    // up outside the rotated OBB, and a point along the new wide axis lands
    // inside it.
    let mut r = ViewportRenderer::new(256, 256);
    let sprite = {
        // 16 wide x 128 tall, ppu 100 -> 0.16 x 1.28 world units.
        let h = Handle::<acacia_render2d::Sprite>::new(AssetId::new());
        let s = acacia_render2d::engine::sprite_from_atlas(
            loaded_atlas_2d(),
            acacia_core::Rect::from_min_max(Vector2::ZERO, Vector2::new(16.0, 128.0)),
            Vec2::splat(0.5),
            100.0,
        );
        acacia_loader::engine::handle_set_loading(&h);
        acacia_loader::engine::handle_set_loaded(&h, s);
        h
    };
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::ZERO)
            .with_local_rotation(std::f32::consts::FRAC_PI_2)
            .with_local_scale(Vector2::ONE)
            .to_world(),
    );
    r.app
        .world
        .add_component(entity, acacia_render2d::engine::sprite_renderer_from_handle(sprite));
    r.entity_to_node.insert(entity, "tall".to_string());
    r.configure_editor_camera_2d();

    // World point 0.5 units along +X: inside the rotated (now-wide) box, but
    // outside the unrotated 0.16-wide box.
    let on_x = world_to_pixel(&r, Vec2::new(0.5, 0.0));
    assert_eq!(
        r.pick_node_at(on_x.x, on_x.y).as_deref(),
        Some("tall"),
        "point along the rotated long axis must hit"
    );
    // World point 0.5 units along +Y: inside the unrotated tall box, but the
    // 90-deg rotation makes the box only 0.16 tall there -> miss.
    let on_y = world_to_pixel(&r, Vec2::new(0.0, 0.5));
    assert_eq!(
        r.pick_node_at(on_y.x, on_y.y),
        None,
        "point along the original long axis must miss after rotation"
    );
}

#[test]
fn pick_2d_overlapping_sprites_topmost_layer_wins() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    let lower = acacia_render2d::engine::sprite_renderer_from_handle(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
        .with_sort_layer(SortLayer::new(0))
        .with_sort_order(SortOrder::new(50));
    let upper = acacia_render2d::engine::sprite_renderer_from_handle(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
        .with_sort_layer(SortLayer::new(1))
        .with_sort_order(SortOrder::new(0));
    spawn_sprite_node(&mut r, "lower", Vec2::ZERO, lower);
    spawn_sprite_node(&mut r, "upper", Vec2::ZERO, upper);
    r.configure_editor_camera_2d();

    // Higher sort_layer wins even though the lower has a higher order.
    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("upper"));
}

#[test]
fn pick_2d_overlapping_sprites_topmost_order_wins_within_layer() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    let back = acacia_render2d::engine::sprite_renderer_from_handle(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
        .with_sort_layer(SortLayer::new(3))
        .with_sort_order(SortOrder::new(1));
    let front = acacia_render2d::engine::sprite_renderer_from_handle(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
        .with_sort_layer(SortLayer::new(3))
        .with_sort_order(SortOrder::new(2));
    spawn_sprite_node(&mut r, "back", Vec2::ZERO, back);
    spawn_sprite_node(&mut r, "front", Vec2::ZERO, front);
    r.configure_editor_camera_2d();

    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("front"));
}

#[test]
fn pick_2d_skips_invisible_sprite() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    let hidden = acacia_render2d::engine::sprite_renderer_from_handle(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
        .with_visible(false);
    spawn_sprite_node(&mut r, "hidden", Vec2::ZERO, hidden);
    r.configure_editor_camera_2d();

    assert_eq!(r.pick_node_at(128.0, 128.0), None);
}

#[test]
fn pick_2d_skips_unloaded_sprite() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    // Has a SpriteRenderer (so 2D mode triggers) but the sprite asset
    // never loads -> nothing visible, nothing to pick.
    let renderer = acacia_render2d::engine::sprite_renderer_from_handle(unloaded_sprite_2d());
    spawn_sprite_node(&mut r, "ghost", Vec2::ZERO, renderer);
    assert!(r.has_2d_editor_surface(), "an unloaded sprite still flips 2D mode on");
    r.configure_editor_camera_2d();

    assert_eq!(r.pick_node_at(128.0, 128.0), None);
}

#[test]
fn pick_2d_pivot_override_shifts_hit_region() {
    crate::initialize_editor_registry();
    // A sprite pivoted at its bottom-left corner extends up-and-right from
    // its position, so the point one quarter-width up-and-right is inside,
    // while the same point relative to a centered pivot would be near the
    // edge. We assert the corner-pivot sprite is hit at a world point that
    // the asset (centered) pivot would miss.
    let mut r = ViewportRenderer::new(256, 256);

    // ppu 100, 64px -> 0.64 world units. Asset pivot is centered (0.5,0.5).
    let centered =
        acacia_render2d::engine::sprite_renderer_from_handle(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    let centered_entity = spawn_sprite_node(&mut r, "centered", Vec2::ZERO, centered);
    r.configure_editor_camera_2d();

    // World point at (0.6, 0.6): outside the centered sprite (half-extent
    // 0.32) -> miss.
    let p = world_to_pixel(&r, Vec2::new(0.6, 0.6));
    assert_eq!(
        r.pick_node_at(p.x, p.y),
        None,
        "(0.6, 0.6) lies outside the centered sprite"
    );

    // Override the pivot to the bottom-left corner (0,0). Now the sprite's
    // body spans [0, 0.64] in both axes from its position, so (0.6, 0.6) is
    // inside it.
    if let Some(mut rend) = r
        .app
        .world
        .get_component_mut::<acacia_render2d::SpriteRenderer>(centered_entity)
    {
        *rend = rend
            .clone()
            .with_pivot_mode(acacia_render2d::PivotMode::Override(Vector2::ZERO));
    }
    assert_eq!(
        r.pick_node_at(p.x, p.y).as_deref(),
        Some("centered"),
        "corner pivot extends the body up-and-right to cover (0.6, 0.6)"
    );
}

#[test]
fn pick_2d_overlapping_y_sorted_sprites_picks_the_one_drawn_on_top() {
    crate::initialize_editor_registry();
    // +Y up: the lower sprite stands in front.
    let front = Vec2::new(0.0, -0.1);
    let (picked, on_top) = pick_overlapping(
        (front, centered_sprite()),
        (Vec2::new(0.0, 0.1), centered_sprite()),
        |world, entity| {
            world.add_component(entity, acacia_render2d::YSort);
        },
    );
    assert_eq!(on_top, Some(front));
    assert_eq!(picked.as_deref(), Some("front"));
}

#[test]
fn pick_2d_overlapping_isometric_sprites_picks_the_one_drawn_on_top() {
    crate::initialize_editor_registry();
    // The default projection sorts by x + y, so (0, -0.2) is in front.
    let front = Vec2::new(0.0, -0.2);
    let (picked, on_top) = pick_overlapping(
        (front, centered_sprite()),
        (Vec2::new(0.1, 0.0), centered_sprite()),
        |world, entity| {
            world.add_component(entity, acacia_render2d::IsometricSort);
        },
    );
    assert_eq!(on_top, Some(front));
    assert_eq!(picked.as_deref(), Some("front"));
}

#[test]
fn pick_2d_translucent_sprite_over_an_opaque_one_of_its_order_wins() {
    crate::initialize_editor_registry();
    // A translucent draw lands after the opaque draws of its order.
    let front = Vec2::new(0.0, 0.05);
    let (picked, on_top) = pick_overlapping(
        (
            front,
            centered_sprite().with_color(acacia_core::Color::new(1.0, 1.0, 1.0, 0.5)),
        ),
        (Vec2::ZERO, centered_sprite()),
        |_, _| {},
    );
    assert_eq!(on_top, Some(front));
    assert_eq!(picked.as_deref(), Some("front"));
}
