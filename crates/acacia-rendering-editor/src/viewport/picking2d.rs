macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_core::Entity;
use glam::Vec2;

use super::ViewportRenderer;

#[doc(hidden)]

$test_visibility fn pick_node_at(renderer: &ViewportRenderer, x: f32, y: f32) -> Option<String> {
    let context = renderer.extension_context();
    renderer.extensions.iter().find_map(|extension| extension.pick_2d(&context, Vec2::new(x, y)))
}

#[doc(hidden)]

$test_visibility fn topmost_sprite_at(renderer: &ViewportRenderer, point: Vec2) -> Option<Entity> {
    let context = renderer.extension_context();
    renderer.extensions.iter().find_map(|extension| extension.sprite_at(&context, point))
}

#[doc(hidden)]

$test_visibility fn sprite_corners(renderer: &ViewportRenderer, entity: Entity) -> Option<[Vec2; 4]> {
    let context = renderer.extension_context();
    renderer.extensions.iter().find_map(|extension| extension.sprite_corners(&context, entity))
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
