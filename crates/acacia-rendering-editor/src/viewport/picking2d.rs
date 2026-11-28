macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_core::Entity;
use acacia_editor_host::world_view::extensions::keep_world_view_hit;
use glam::Vec2;

use super::ViewportRenderer;

/// The topmost node of the 2D layer under device pixel `(x, y)`, through the
/// editor's 2D camera.
#[doc(hidden)]
$test_visibility fn pick_node_at(renderer: &ViewportRenderer, x: f32, y: f32) -> Option<String> {
    let point = renderer.view_2d.as_ref()?.screen_to_world(
        &renderer.app.world,
        renderer.view_size(),
        Vec2::new(x, y),
    )?;
    let context = renderer.extension_context();
    // Topmost-wins: the entity that renders on top is the one that picks.
    let mut best = None;
    for extension in &renderer.extensions {
        if let Some((order, entity)) = extension.pick_2d(&context, point) {
            keep_world_view_hit(&mut best, order, entity);
        }
    }
    let (_, entity) = best?;
    renderer.entity_to_node.get(&entity).cloned()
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
