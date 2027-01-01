//! The world transform the editor reports for a 3D node: its parent chain
//! composed as the runtime composes it, and the local transform that keeps
//! a node's world transform under another parent.

use acacia_core::Quaternion;
use acacia_ecs::{Transform3D, WorldTransform3D};
use acacia_editor::package::WorldTransform3DProvider;
use acacia_node::TransformData3D;

const WORLD_TRANSFORM: WorldTransform3DProvider = WorldTransform3DProvider {
    package: "acacia-rendering3d",
    compose,
    localize,
};

/// Compose a 3D chain with the runtime's own transform math, so the editor
/// reports the world transform the game computes.
fn compose(chain: &[TransformData3D]) -> TransformData3D {
    data(&world(chain))
}

/// The local transform that gives a node `pose` under `parent`, with the
/// runtime's own math for a reparent that keeps the world pose.
fn localize(parent: &[TransformData3D], pose: &TransformData3D) -> TransformData3D {
    let mut local = Transform3D::identity();
    local.set_world_pose(&world(parent), &world(std::slice::from_ref(pose)));
    TransformData3D {
        position: local.local_position().to_array(),
        rotation: local.local_rotation().to_array(),
        scale: local.local_scale().to_array(),
    }
}

/// The world transform of `chain`, root first; the identity for none.
fn world(chain: &[TransformData3D]) -> WorldTransform3D {
    let mut locals = chain.iter().map(|local| {
        Transform3D::identity()
            .with_local_position(local.position.into())
            .with_local_rotation(Quaternion::from_array(local.rotation))
            .with_local_scale(local.scale.into())
    });
    let mut global = locals.next().unwrap_or_else(Transform3D::identity).to_world();
    for local in locals {
        global = global.combined_with_local(&local);
    }
    global
}

fn data(world: &WorldTransform3D) -> TransformData3D {
    TransformData3D {
        position: world.position().to_array(),
        rotation: world.rotation().to_array(),
        scale: world.scale().to_array(),
    }
}

#[cfg(test)]
#[path = "tests/world_transform3d.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(WORLD_TRANSFORM);
}
