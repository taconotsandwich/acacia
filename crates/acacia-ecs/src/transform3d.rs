use alloc::vec::Vec;

use acacia_derive::Component;
use glam::{Affine3A, Quat, Vec3};
use hashbrown::HashSet;

use acacia_core::{ComponentTypeId, Entity};

use crate::hierarchy::{Children, Parent};
use crate::transform_depth::sort_entities_by_hierarchy_depth;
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
        self.enqueue_transform_children_3d(&mut stack, entity, children_tid);
        while let Some((_, child)) = stack.pop() {
            if !seen.insert(child) || self.get_component::<LocalTransform3D>(child).is_none() {
                continue;
            }
            if let Some(global) = self.get_component::<GlobalTransform3D>(child) {
                poses.push((child, *global));
            }
            self.enqueue_transform_children_3d(&mut stack, child, children_tid);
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
        let read = self.change_read(&self.transform_3d_changes);
        let local_tid = ComponentTypeId::of::<LocalTransform3D>();
        let global_tid = ComponentTypeId::of::<GlobalTransform3D>();
        let children_tid = ComponentTypeId::of::<Children>();
        let parent_tid = ComponentTypeId::of::<Parent>();
        // An entity whose local transform and parent both changed is listed
        // twice; the `propagated` check below visits it once.
        let mut dirty: Vec<_> = self
            .iter_component_changes_by_id(local_tid, read)
            .map(|change| change.entity)
            .collect();
        dirty.extend(
            self.iter_component_changes_by_id(parent_tid, read)
                .map(|change| change.entity)
                .filter(|entity| self.get_component::<LocalTransform3D>(*entity).is_some()),
        );
        sort_entities_by_hierarchy_depth(self, &mut dirty, parent_tid);
        let mut propagated = HashSet::new();
        let mut child_stack = Vec::new();
        for entity in dirty {
            if !self.is_alive(entity) || propagated.contains(&entity) {
                continue;
            }
            let Some(local) = self
                .get_component_by_id::<LocalTransform3D>(entity, local_tid)
                .map(|value| *value)
            else {
                continue;
            };
            let parent = self
                .get_component_by_id::<Parent>(entity, parent_tid)
                .map(|parent| parent.0);
            let global = match parent {
                None => local.to_global(),
                Some(parent) => match self
                    .get_component_by_id::<GlobalTransform3D>(parent, global_tid)
                    .map(|value| *value)
                {
                    Some(parent_global) => combine(&parent_global, &local),
                    // The parent's own transform is not propagated yet.
                    None if self
                        .get_component_by_id::<LocalTransform3D>(parent, local_tid)
                        .is_some() =>
                    {
                        continue;
                    }
                    // A parent without a 3D transform (a general node) leaves
                    // this node a transform root.
                    None => local.to_global(),
                },
            };

            propagated.insert(entity);
            if self.write_global_transform_3d_if_changed(entity, global, global_tid) {
                self.propagate_changed_children_3d(
                    entity,
                    local_tid,
                    global_tid,
                    children_tid,
                    &mut child_stack,
                    &mut propagated,
                );
            }
        }
        self.transform_3d_changes.advance_to(read.through());
    }

    fn propagate_changed_children_3d(
        &mut self,
        entity: Entity,
        local_tid: ComponentTypeId,
        global_tid: ComponentTypeId,
        children_tid: ComponentTypeId,
        child_stack: &mut Vec<(Entity, Entity)>,
        propagated: &mut HashSet<Entity>,
    ) {
        self.enqueue_transform_children_3d(child_stack, entity, children_tid);
        while let Some((parent, child)) = child_stack.pop() {
            if !self.is_alive(child) || !propagated.insert(child) {
                continue;
            }
            let Some(local) = self
                .get_component_by_id::<LocalTransform3D>(child, local_tid)
                .map(|value| *value)
            else {
                continue;
            };
            let Some(parent_global) = self
                .get_component_by_id::<GlobalTransform3D>(parent, global_tid)
                .map(|value| *value)
            else {
                continue;
            };
            let global = combine(&parent_global, &local);
            if self.write_global_transform_3d_if_changed(child, global, global_tid) {
                self.enqueue_transform_children_3d(child_stack, child, children_tid);
            }
        }
    }

    fn enqueue_transform_children_3d(
        &self,
        child_stack: &mut Vec<(Entity, Entity)>,
        parent: Entity,
        children_tid: ComponentTypeId,
    ) {
        if let Some(children) = self.get_component_by_id::<Children>(parent, children_tid) {
            child_stack.reserve(children.0.len());
            child_stack.extend(children.0.iter().rev().map(|child| (parent, *child)));
        }
    }

    fn write_global_transform_3d_if_changed(
        &mut self,
        entity: Entity,
        global: GlobalTransform3D,
        global_tid: ComponentTypeId,
    ) -> bool {
        let existing = self
            .get_component_by_id::<GlobalTransform3D>(entity, global_tid)
            .map(|existing| *existing == global);
        match existing {
            Some(true) => false,
            Some(false) => {
                *self
                    .get_component_mut_by_id::<GlobalTransform3D>(entity, global_tid)
                    .expect("global transform was read above") = global;
                true
            }
            None => {
                self.add_component(entity, global);
                true
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/transform3d/dirty_flag_tests/mod.rs"]
mod dirty_flag_tests;
#[cfg(test)]
#[path = "tests/transform3d/mod.rs"]
mod tests;
