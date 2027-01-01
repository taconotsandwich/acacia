use super::*;
use acacia_core::Vector2;
use acacia_core::engine::ToScript;

// --- 2D sprite/tilemap picking -----------------------------------------

/// Spawn a sprite node and register it for picking. Returns the node id.
#[cfg(feature = "rendering2d-test-support")]
pub fn spawn_sprite_node(
    r: &mut ViewportRenderer,
    id: &str,
    position: Vec2,
    renderer: acacia_render2d::SpriteRenderer,
) -> Entity {
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(0.0)
            .with_local_scale(Vector2::ONE)
            .to_world(),
    );
    r.app.world.add_component(entity, renderer);
    r.entity_to_node.insert(entity, id.to_string());
    entity
}
