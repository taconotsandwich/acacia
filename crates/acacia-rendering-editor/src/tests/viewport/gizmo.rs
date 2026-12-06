use super::*;

/// Register a selectable world node at `pos` with the given node id.
pub fn node_at(renderer: &mut ViewportRenderer, id: &str, pos: Vec3) -> Entity {
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(entity, at(pos));
    renderer.entity_to_node.insert(entity, id.to_string());
    entity
}

pub fn identity_transform() -> NodePose3D {
    NodePose3D::IDENTITY
}
