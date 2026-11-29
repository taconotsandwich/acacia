//! The world transform the editor reports for a 3D node: its parent chain
//! composed as the runtime composes it.

use acacia_ecs::LocalTransform3D;
use acacia_editor::package::WorldTransform3DProvider;
use acacia_node::TransformData3D;
use glam::Quat;

const WORLD_TRANSFORM: WorldTransform3DProvider = WorldTransform3DProvider {
    package: "acacia-rendering3d",
    compose,
};

/// Compose a 3D chain with the runtime's own transform math, so the editor
/// reports the world transform the game computes.
fn compose(chain: &[TransformData3D]) -> TransformData3D {
    let mut locals = chain.iter().map(|local| LocalTransform3D {
        position: local.position.into(),
        rotation: Quat::from_array(local.rotation),
        scale: local.scale.into(),
    });
    let mut global = locals
        .next()
        .expect("the chain holds the target")
        .to_global();
    for local in locals {
        global = global.combined_with_local(&local);
    }
    TransformData3D {
        position: global.position.to_array(),
        rotation: global.rotation.to_array(),
        scale: global.scale.to_array(),
    }
}

#[cfg(test)]
#[path = "tests/world_transform_3d.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(WORLD_TRANSFORM);
}
