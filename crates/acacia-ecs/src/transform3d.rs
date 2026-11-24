use alloc::vec::Vec;

use acacia_derive::Component;
use glam::{Affine3A, Quat, Vec3};
use hashbrown::HashSet;

use acacia_core::{ComponentTypeId, Entity};

use crate::change_detection::{ChangeCursor, ChangeReader};
use crate::hierarchy::Children;
use crate::transform_propagation::TransformSpace;
use crate::world::World;
use crate::{TransformMotionResets, TransformTeleportError};

/// Parent-relative transform, written by gameplay code.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct LocalTransform3D {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl LocalTransform3D {
    pub fn identity() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    pub fn to_global(&self) -> GlobalTransform3D {
        GlobalTransform3D {
            position: self.position,
            rotation: self.rotation,
            scale: self.scale,
        }
    }
}

impl Default for LocalTransform3D {
    fn default() -> Self {
        Self::identity()
    }
}

/// World-space transform, computed by the engine. Never written by gameplay.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct GlobalTransform3D {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl GlobalTransform3D {
    pub fn identity() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    /// Combine this world-space transform (treated as a parent) with a child's
    /// local-space transform to produce the child's world-space transform.
    ///
    /// This is the same composition transform propagation applies, exposed so
    /// callers outside this crate (e.g. the scripting read-through overlay) can
    /// recompute a world transform from an overlaid local transform without
    /// duplicating the affine math.
    pub fn combined_with_local(&self, child: &LocalTransform3D) -> GlobalTransform3D {
        combine(self, child)
    }
}

impl Default for GlobalTransform3D {
    fn default() -> Self {
        Self::identity()
    }
}

/// Combine a parent's world-space transform with a child's local-space transform
/// to produce the child's world-space transform.
pub(crate) fn combine(parent: &GlobalTransform3D, child: &LocalTransform3D) -> GlobalTransform3D {
    let parent_affine =
        Affine3A::from_scale_rotation_translation(parent.scale, parent.rotation, parent.position);
    let child_affine =
        Affine3A::from_scale_rotation_translation(child.scale, child.rotation, child.position);
    let combined = parent_affine * child_affine;
    let (scale, rotation, position) = combined.to_scale_rotation_translation();
    GlobalTransform3D {
        position,
        rotation,
        scale,
    }
}

/// Push `parent`'s children onto a depth-first stack, first child on top.
fn enqueue_children(
    world: &World,
    children: ComponentTypeId,
    stack: &mut Vec<Entity>,
    parent: Entity,
) {
    if let Some(list) = world.get_component_by_id::<Children>(parent, children) {
        stack.reserve(list.0.len());
        stack.extend(list.0.iter().rev().copied());
    }
}

impl World {
    /// Set a local pose without its jump contributing object motion. Later
    /// ordinary writes are measured from this destination. Descendants whose
    /// world pose follows this transform share the reset.
    pub fn teleport_transform_3d(
        &mut self,
        entity: Entity,
        pose: LocalTransform3D,
    ) -> Result<(), TransformTeleportError> {
        self.validate_transform_motion_write(entity)?;
        if let Some(local) = self.get_component_mut::<LocalTransform3D>(entity) {
            *local = pose;
        } else {
            self.add_component(entity, pose);
        }
        self.propagate_transforms_3d();
        let mut poses = Vec::new();
        if let Some(global) = self.get_component::<GlobalTransform3D>(entity) {
            poses.push((entity, *global));
        }
        let children_tid = ComponentTypeId::of::<Children>();
        let mut stack = Vec::new();
        let mut seen = HashSet::new();
        seen.insert(entity);
        enqueue_children(self, children_tid, &mut stack, entity);
        while let Some(child) = stack.pop() {
            if !seen.insert(child) || self.get_component::<LocalTransform3D>(child).is_none() {
                continue;
            }
            if let Some(global) = self.get_component::<GlobalTransform3D>(child) {
                poses.push((child, *global));
            }
            enqueue_children(self, children_tid, &mut stack, child);
        }
        if self.get_resource::<TransformMotionResets>().is_none() {
            self.insert_resource(TransformMotionResets::default());
        }
        self.resource_mut::<TransformMotionResets>()
            .extend(poses.into_iter().map(|(entity, pose)| {
                (
                    entity,
                    glam::Mat4::from_scale_rotation_translation(
                        pose.scale,
                        pose.rotation,
                        pose.position,
                    ),
                )
            }));
        Ok(())
    }

    /// Propagate LocalTransform3D components through the hierarchy to compute
    /// GlobalTransform3D components.
    ///
    /// Starts from changed local transforms and parent assignments. Clean
    /// roots and unrelated child links are not visited. A node whose parent
    /// carries no 3D transform is a root.
    pub fn propagate_transforms_3d(&mut self) {
        crate::transform_propagation::propagate::<Space3D>(self);
    }
}

/// The 3D transform pair, for the propagation shared with 2D.
struct Space3D;

impl TransformSpace for Space3D {
    type Local = LocalTransform3D;
    type Global = GlobalTransform3D;

    fn root(local: &LocalTransform3D) -> GlobalTransform3D {
        local.to_global()
    }

    fn combine(parent: &GlobalTransform3D, local: &LocalTransform3D) -> GlobalTransform3D {
        combine(parent, local)
    }

    fn changes(world: &World) -> ChangeReader {
        world.transform_3d_changes
    }

    fn advance(world: &mut World, cursor: ChangeCursor) {
        world.transform_3d_changes.advance_to(cursor);
    }
}

#[cfg(test)]
#[path = "tests/transform3d/dirty_flag_tests/mod.rs"]
mod dirty_flag_tests;
#[cfg(test)]
#[path = "tests/transform3d/mod.rs"]
mod tests;
