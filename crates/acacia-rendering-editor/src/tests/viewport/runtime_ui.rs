use super::*;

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
        GlobalTransform2D {
            position,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    r.app.world.add_component(entity, renderer);
    r.entity_to_node.insert(entity, id.to_string());
    entity
}
