//! Culling a sprite by the quad it draws.

use acacia_core::Vector2;
use acacia_core::engine::ToGlam;
use core::f32::consts::FRAC_PI_4;

use super::*;

/// A bar 4 by 0.2 world units, pivoted at `pivot`.
fn bar(pivot: Vec2) -> Handle<Sprite> {
    let sprite = crate::engine::sprite_from_atlas(
        loaded_atlas(),
        Rect::from_min_max(Vector2::ZERO, Vector2::new(400.0, 20.0)),
        pivot,
        100.0,
    );
    let handle = Handle::<Sprite>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, sprite);
    handle
}

/// Whether the bar, turned 45 degrees about `pivot` and placed where
/// `position` puts it relative to the camera's view, survives culling.
fn turned_bar_is_drawn(pivot: Vec2, position: impl FnOnce(Rect) -> Vec2) -> bool {
    let screen = ScreenSize::new(800, 600);
    let mut world = world_with_camera((screen.width(), screen.height()));
    let view = crate::camera2d::viewport_rect(&Camera2D::default(), Vec2::ZERO, &screen, &Render2DSettings::default());
    let entity = world.spawn();
    world.add_component(entity, crate::engine::sprite_renderer_from_handle(bar(pivot)));
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(position(view), FRAC_PI_4, Vec2::ONE),
    );
    !collect_sprites(&world).sprites.is_empty()
}

#[test]
fn a_turned_sprite_reaching_into_the_view_from_its_pivot_is_drawn() {
    // Pivoted at its right end beyond the view's top-right corner, the bar
    // reaches down and left across the view's right edge.
    assert!(turned_bar_is_drawn(Vec2::new(1.0, 0.5), |view| {
        view.max().to_glam() + Vec2::new(2.5, 0.5)
    }));
}

#[test]
fn a_turned_sprite_reaching_away_from_the_view_is_culled() {
    // Pivoted at its left end just beyond the view's right edge, the bar
    // reaches up and right, away from the view.
    assert!(!turned_bar_is_drawn(Vec2::new(0.0, 0.5), |view| {
        Vec2::new(view.max().x + 1.0, view.max().y - 1.0)
    }));
}
