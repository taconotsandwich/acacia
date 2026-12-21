use acacia_ecs::Transform2D;
use acacia_editor::package::WorldTransform2DProvider;
use acacia_node::TransformData2D;

const WORLD_TRANSFORM: WorldTransform2DProvider = WorldTransform2DProvider {
    package: "acacia-rendering2d",
    compose,
};

/// Compose a 2D chain with the runtime's own transform math, so the editor
/// reports the world transform the game computes.
fn compose(chain: &[TransformData2D]) -> TransformData2D {
    let mut locals = chain.iter().map(|local| {
        Transform2D::identity()
            .with_local_position(local.position.into())
            .with_local_rotation(local.rotation)
            .with_local_scale(local.scale.into())
    });
    let mut global = locals.next().expect("the chain holds the target").to_world();
    for local in locals {
        global = global.combined_with_local(&local);
    }
    TransformData2D {
        position: global.position().to_array(),
        rotation: global.rotation(),
        scale: global.scale().to_array(),
    }
}

#[cfg(test)]
#[path = "tests/world_transform.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(WORLD_TRANSFORM);
}
