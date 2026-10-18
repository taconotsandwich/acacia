//! Culling a sprite by the quad it draws.

use core::f32::consts::FRAC_PI_4;

use super::*;

/// A bar 4 by 0.2 world units, pivoted at `pivot`.
fn bar(pivot: Vec2) -> Handle<Sprite> {
    let sprite = Sprite::from_atlas(
        loaded_atlas(),
        Rect2::new(Vec2::ZERO, Vec2::new(400.0, 20.0)),
        pivot,
        100.0,
    );
    let handle = Handle::<Sprite>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(sprite);
    handle
}

/// Whether the bar, turned 45 degrees about `pivot` and placed where
/// `position` puts it relative to the camera's view, survives culling.
fn turned_bar_is_drawn(pivot: Vec2, position: impl FnOnce(Rect2) -> Vec2) -> bool {
    let screen = ScreenSize {
        width: 800,
        height: 600,
    };
    let mut world = world_with_camera((screen.width, screen.height));
    let view = crate::camera2d::viewport_rect(
        &Camera2D::default(),
        Vec2::ZERO,
        &screen,
        &PixelsPerUnit::default(),
    );
    let entity = world.spawn();
    world.add_component(entity, SpriteRenderer::new(bar(pivot)));
    world.add_component(
        entity,
        GlobalTransform2D {
            position: position(view),
            rotation: FRAC_PI_4,
            scale: Vec2::ONE,
        },
    );
    !collect_sprites(&world).sprites.is_empty()
}

#[test]
fn a_turned_sprite_reaching_into_the_view_from_its_pivot_is_drawn() {
    // Pivoted at its right end beyond the view's top-right corner, the bar
    // reaches down and left across the view's right edge.
    assert!(turned_bar_is_drawn(Vec2::new(1.0, 0.5), |view| {
        view.max + Vec2::new(2.5, 0.5)
    }));
}

#[test]
fn a_turned_sprite_reaching_away_from_the_view_is_culled() {
    // Pivoted at its left end just beyond the view's right edge, the bar
    // reaches up and right, away from the view.
    assert!(!turned_bar_is_drawn(Vec2::new(0.0, 0.5), |view| {
        Vec2::new(view.max.x + 1.0, view.max.y - 1.0)
    }));
}
