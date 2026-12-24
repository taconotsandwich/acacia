//! The world transform the editor reports for a 2D node: its parent chain
//! composed as the runtime composes it, and the local transform that keeps
//! a node's world transform under another parent.

use acacia_ecs::{Transform2D, WorldTransform2D};
use acacia_editor::package::WorldTransform2DProvider;
use acacia_node::TransformData2D;

const WORLD_TRANSFORM: WorldTransform2DProvider = WorldTransform2DProvider {
    package: "acacia-rendering2d",
    compose,
    localize,
};

/// Compose a 2D chain with the runtime's own transform math, so the editor
/// reports the world transform the game computes.
fn compose(chain: &[TransformData2D]) -> TransformData2D {
    let global = world(chain);
    TransformData2D {
        position: global.position().to_array(),
        rotation: global.rotation(),
        scale: global.scale().to_array(),
    }
}

/// The local transform that gives a node `pose` under `parent`, with the
/// runtime's own math for a reparent that keeps the world pose.
fn localize(parent: &[TransformData2D], pose: &TransformData2D) -> TransformData2D {
    let mut local = Transform2D::identity();
    local.set_world_pose(&world(parent), &world(std::slice::from_ref(pose)));
    TransformData2D {
        position: local.local_position().to_array(),
        rotation: local.local_rotation(),
        scale: local.local_scale().to_array(),
    }
}

/// The world transform of `chain`, root first; the identity for none.
fn world(chain: &[TransformData2D]) -> WorldTransform2D {
    let mut locals = chain.iter().map(|local| {
        Transform2D::identity()
            .with_local_position(local.position.into())
            .with_local_rotation(local.rotation)
            .with_local_scale(local.scale.into())
    });
    let mut global = locals.next().unwrap_or_else(Transform2D::identity).to_world();
    for local in locals {
        global = global.combined_with_local(&local);
    }
    global
}

#[cfg(test)]
#[path = "tests/world_transform.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(WORLD_TRANSFORM);
}
