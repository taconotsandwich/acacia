//! 2D transform components and propagation.
//!
//! Parallel to [`crate::transform`] (3D) but with `Vec2` positions, scalar
//! rotation in radians, and `glam::Affine2` for composition. Entities with
//! `LocalTransform2D` live in disjoint archetypes from entities with the 3D
//! `LocalTransform3D`, so [`World::propagate_transforms_2d`] and
//! [`World::propagate_transforms`] never touch the same entity and can be
//! scheduled in parallel.
//!
//! The Acacia engine uses `+Y up` (matches the 3D side). Rotation is in
//! radians on the Rust side; C# wrappers convert to/from degrees.

use alloc::vec::Vec;

use acacia_derive::Component;
use glam::{Affine2, Vec2};
use hashbrown::HashSet;

use acacia_core::{ComponentTypeId, Entity};

use crate::hierarchy::{Children, Parent};
use crate::transform_depth::sort_entities_by_hierarchy_depth;
use crate::world::World;

/// 2D affine transform (rotation+scale matrix + translation).
///
/// Alias for [`glam::Affine2`] so the public Acacia API matches the spec
/// naming. `Affine2D = Mat2 + Vec2`; composition is `2x2` matmul + vec add,
/// cheaper than the 3D `Affine3A` 4x4 form.
pub use glam::Affine2 as Affine2D;

/// Parent-relative 2D transform, written by gameplay code.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct LocalTransform2D {
    pub position: Vec2,
    /// Rotation in radians. C# bindings expose this as degrees.
    pub rotation: f32,
    pub scale: Vec2,
}

impl LocalTransform2D {
    pub fn identity() -> Self {
        Self {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    /// Build the 2x3 affine matrix for this local transform.
    pub fn affine(&self) -> Affine2D {
        Affine2::from_scale_angle_translation(self.scale, self.rotation, self.position)
    }

    /// Promote a local transform to a global transform verbatim (no parent).
    pub fn to_global(&self) -> GlobalTransform2D {
        GlobalTransform2D {
            position: self.position,
            rotation: self.rotation,
            scale: self.scale,
        }
    }
}

impl Default for LocalTransform2D {
    fn default() -> Self {
        Self::identity()
    }
}

/// World-space 2D transform, computed by the engine. Never written by gameplay.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct GlobalTransform2D {
    pub position: Vec2,
    pub rotation: f32,
    pub scale: Vec2,
}

impl GlobalTransform2D {
    pub fn identity() -> Self {
        Self {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    /// Build the 2x3 affine matrix for this global transform.
    pub fn affine(&self) -> Affine2D {
        Affine2::from_scale_angle_translation(self.scale, self.rotation, self.position)
    }

    /// Combine this world-space transform (treated as a parent) with a child's
    /// local-space transform to produce the child's world-space transform.
    ///
    /// This is the same composition transform propagation applies (see
    /// [`combine_2d`]), exposed so callers outside this crate (e.g. the
    /// scripting read-through overlay) can recompute a world transform from an
    /// overlaid local transform without duplicating the affine math.
    pub fn combined_with_local(&self, child: &LocalTransform2D) -> GlobalTransform2D {
        combine_2d(self, child)
    }
}

impl Default for GlobalTransform2D {
    fn default() -> Self {
        Self::identity()
    }
}

/// Decompose a 2D affine into `(scale, angle, translation)`, the inverse
/// of [`Affine2D::from_scale_angle_translation`].
///
/// A rotation and scale decompose two ways, `(scale, angle)` and
/// `(-scale, angle + PI)`. glam's `to_scale_angle_translation` always
/// puts a flip on x, so a y flip comes back as an x flip plus a half
/// turn. This keeps the flip on the axis that carries it: `scale.y` is
/// negative when `flip_y` is set, and `scale.x` takes the sign the
/// determinant leaves.
pub fn decompose_affine_2d(affine: Affine2D, flip_y: bool) -> (Vec2, f32, Vec2) {
    let matrix = affine.matrix2;
    let y_sign = if flip_y { -1.0 } else { 1.0 };
    let x_sign = if matrix.determinant() < 0.0 {
        -y_sign
    } else {
        y_sign
    };
    let y_axis = matrix.y_axis * y_sign;
    (
        Vec2::new(
            matrix.x_axis.length() * x_sign,
            matrix.y_axis.length() * y_sign,
        ),
        // Turned back a quarter, the unflipped y axis points along the
        // rotation.
        Vec2::new(y_axis.y, -y_axis.x).to_angle(),
        affine.translation,
    )
}

/// Combine a parent's world-space transform with a child's local-space
/// transform to produce the child's world-space transform.
///
/// The result keeps each flip on the axis that carries it (see
/// [`decompose_affine_2d`]): `scale.y` is negative when exactly one of
/// the parent and the child flips y.
pub(crate) fn combine_2d(
    parent: &GlobalTransform2D,
    child: &LocalTransform2D,
) -> GlobalTransform2D {
    let flip_y = (parent.scale.y < 0.0) != (child.scale.y < 0.0);
    let (scale, rotation, position) = decompose_affine_2d(parent.affine() * child.affine(), flip_y);
    GlobalTransform2D {
        position,
        rotation,
        scale,
    }
}

impl World {
    /// Propagate `LocalTransform2D`s through the hierarchy to compute
    /// `GlobalTransform2D`s.
    ///
    /// Mirrors [`World::propagate_transforms`] (3D): starts from changed local
    /// transforms and parent assignments, without visiting clean roots or
    /// unrelated child links. A node whose parent carries no 2D transform is a
    /// root.
    pub fn propagate_transforms_2d(&mut self) {
        let read = self.change_read(&self.transform_2d_changes);
        let local_tid = ComponentTypeId::of::<LocalTransform2D>();
        let global_tid = ComponentTypeId::of::<GlobalTransform2D>();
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
                .filter(|entity| self.get_component::<LocalTransform2D>(*entity).is_some()),
        );
        sort_entities_by_hierarchy_depth(self, &mut dirty, parent_tid);
        let mut propagated = HashSet::new();
        let mut child_stack = Vec::new();
        for entity in dirty {
            if !self.is_alive(entity) || propagated.contains(&entity) {
                continue;
            }
            let Some(local) = self
                .get_component_by_id::<LocalTransform2D>(entity, local_tid)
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
                    .get_component_by_id::<GlobalTransform2D>(parent, global_tid)
                    .map(|value| *value)
                {
                    Some(parent_global) => combine_2d(&parent_global, &local),
                    // The parent's own transform is not propagated yet.
                    None if self
                        .get_component_by_id::<LocalTransform2D>(parent, local_tid)
                        .is_some() =>
                    {
                        continue;
                    }
                    // A parent without a 2D transform (a general node) leaves
                    // this node a transform root.
                    None => local.to_global(),
                },
            };

            propagated.insert(entity);
            if self.write_global_transform_2d_if_changed(entity, global, global_tid) {
                self.propagate_changed_children_2d(
                    entity,
                    local_tid,
                    global_tid,
                    children_tid,
                    &mut child_stack,
                    &mut propagated,
                );
            }
        }
        self.transform_2d_changes.advance_to(read.through());
    }

    fn propagate_changed_children_2d(
        &mut self,
        entity: Entity,
        local_tid: ComponentTypeId,
        global_tid: ComponentTypeId,
        children_tid: ComponentTypeId,
        child_stack: &mut Vec<(Entity, Entity)>,
        propagated: &mut HashSet<Entity>,
    ) {
        self.enqueue_transform_children_2d(child_stack, entity, children_tid);
        while let Some((parent, child)) = child_stack.pop() {
            if !self.is_alive(child) || !propagated.insert(child) {
                continue;
            }
            let Some(local) = self
                .get_component_by_id::<LocalTransform2D>(child, local_tid)
                .map(|value| *value)
            else {
                continue;
            };
            let Some(parent_global) = self
                .get_component_by_id::<GlobalTransform2D>(parent, global_tid)
                .map(|value| *value)
            else {
                continue;
            };
            let global = combine_2d(&parent_global, &local);
            if self.write_global_transform_2d_if_changed(child, global, global_tid) {
                self.enqueue_transform_children_2d(child_stack, child, children_tid);
            }
        }
    }

    fn enqueue_transform_children_2d(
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

    fn write_global_transform_2d_if_changed(
        &mut self,
        entity: Entity,
        global: GlobalTransform2D,
        global_tid: ComponentTypeId,
    ) -> bool {
        let existing = self
            .get_component_by_id::<GlobalTransform2D>(entity, global_tid)
            .map(|existing| *existing == global);
        match existing {
            Some(true) => false,
            Some(false) => {
                *self
                    .get_component_mut_by_id::<GlobalTransform2D>(entity, global_tid)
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
#[path = "tests/transform2d/dirty_flag_tests/mod.rs"]
mod dirty_flag_tests;
#[cfg(test)]
#[path = "tests/transform2d/mod.rs"]
mod tests;
