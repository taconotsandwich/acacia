use super::runtime_ui::spawn_sprite_node;
use super::*;

/// The position of the sprite the 2D pass draws last, which is on top.
pub fn drawn_on_top(r: &ViewportRenderer) -> Option<Vec2> {
    let frame = acacia_render2d::collect_sprites(&r.app.world);
    frame.sprites.last().map(|sprite| {
        Vec2::new(
            sprite.instance.affine2_row0[2],
            sprite.instance.affine2_row1[2],
        )
    })
}

/// Spawn two overlapping sprites, `front` first so an entity tie-break
/// would put it underneath, `mark` each, and pick at the origin.
pub fn pick_overlapping(
    front: (Vec2, acacia_render2d::SpriteRenderer),
    back: (Vec2, acacia_render2d::SpriteRenderer),
    mark: fn(&mut acacia_ecs::World, Entity),
) -> (Option<String>, Option<Vec2>) {
    let mut r = ViewportRenderer::new(256, 256);
    for (id, (position, renderer)) in [("front", front), ("back", back)] {
        let entity = spawn_sprite_node(&mut r, id, position, renderer);
        mark(&mut r.app.world, entity);
    }
    r.configure_editor_camera_2d();
    (r.pick_node_at(128.0, 128.0), drawn_on_top(&r))
}

pub fn centered_sprite() -> acacia_render2d::SpriteRenderer {
    acacia_render2d::SpriteRenderer::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
}
