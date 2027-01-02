use alloc::vec::Vec;

use acacia_derive::Component;
use glam::{Affine3A, Mat3, Quat};
use hashbrown::HashSet;

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{ComponentTypeId, Entity, Quaternion, Vector3};

use crate::change_detection::{ChangeCursor, ChangeReader};
use crate::hierarchy::Children;
use crate::transform_propagation::TransformSpace;
use crate::world::World;
use crate::{TransformMotionResets, TransformTeleportError};

/// Parent-relative transform, written by gameplay code.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[serde(default)]
pub struct Transform3D {
    pub(crate) position: Vector3,
    pub(crate) rotation: Quaternion,
    pub(crate) scale: Vector3,
}

impl Transform3D {
    pub const fn identity() -> Self {
        Self {
            position: Vector3::ZERO,
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        }
    }

    pub const fn local_position(&self) -> Vector3 {
        self.position
    }

    pub fn set_local_position(&mut self, position: Vector3) {
        self.position = position;
    }

    pub const fn with_local_position(mut self, position: Vector3) -> Self {
        self.position = position;
        self
    }

    pub const fn local_rotation(&self) -> Quaternion {
        self.rotation
    }

    pub fn set_local_rotation(&mut self, rotation: Quaternion) {
        self.rotation = rotation;
    }

    pub const fn with_local_rotation(mut self, rotation: Quaternion) -> Self {
        self.rotation = rotation;
        self
    }

    pub const fn local_scale(&self) -> Vector3 {
        self.scale
    }

    pub fn set_local_scale(&mut self, scale: Vector3) {
        self.scale = scale;
    }

    pub const fn with_local_scale(mut self, scale: Vector3) -> Self {
        self.scale = scale;
        self
    }

    pub fn to_world(&self) -> WorldTransform3D {
        WorldTransform3D {
            position: self.position,
            rotation: self.rotation,
            scale: self.scale,
        }
    }

    /// Move by `offset` in the parent's space, the frame the local position
    /// is in.
    pub fn move_local(&mut self, offset: Vector3) {
        self.position += offset;
    }

    /// Move by `offset` in world space, under a parent whose world transform
    /// is `parent` ([`WorldTransform3D::identity`] for a root).
    pub fn move_world(&mut self, parent: &WorldTransform3D, offset: Vector3) {
        let world = parent.transform_point(self.position) + offset;
        self.position = parent.inverse_transform_point(world);
    }

    /// Apply `rotation` before the local rotation, in the parent's space.
    pub fn rotate_local(&mut self, rotation: Quaternion) {
        self.rotation = rotation * self.rotation;
    }

    /// Apply `rotation` in world space, under a parent whose world transform
    /// is `parent`.
    pub fn rotate_world(&mut self, parent: &WorldTransform3D, rotation: Quaternion) {
        let world = rotation * (parent.rotation * self.rotation);
        self.rotation = parent.rotation.inverse() * world;
    }

    /// Turn so the local +Z axis points at `target` in world space, under a
    /// parent whose world transform is `parent`. A target closer than
    /// `1e-4` leaves the rotation as it is.
    pub fn look_at(&mut self, parent: &WorldTransform3D, target: Vector3) {
        let direction = target - parent.transform_point(self.position);
        if direction.length_squared() < LOOK_AT_MIN_DISTANCE_SQUARED {
            return;
        }
        let world = rotation_from_forward(direction.normalize());
        self.rotation = parent.rotation.inverse() * world;
    }

    /// Place this node at the world position `position`, under a parent whose
    /// world transform is `parent`.
    pub fn set_world_position(&mut self, parent: &WorldTransform3D, position: Vector3) {
        self.position = parent.inverse_transform_point(position);
    }

    /// Give this node the world rotation `rotation`, under a parent whose
    /// world transform is `parent`.
    pub fn set_world_rotation(&mut self, parent: &WorldTransform3D, rotation: Quaternion) {
        self.rotation = parent.rotation.inverse() * rotation;
    }

    /// Give this node the world scale `scale`, under a parent whose world
    /// transform is `parent`. An axis the parent scales to zero gets zero.
    pub fn set_world_scale(&mut self, parent: &WorldTransform3D, scale: Vector3) {
        self.scale = divide_or_zero(scale, parent.scale);
    }

    /// Give this node the world pose `pose`, under a parent whose world
    /// transform is `parent`.
    pub fn set_world_pose(&mut self, parent: &WorldTransform3D, pose: &WorldTransform3D) {
        self.set_world_position(parent, pose.position);
        self.set_world_rotation(parent, pose.rotation);
        self.set_world_scale(parent, pose.scale);
    }
}

impl Default for Transform3D {
    fn default() -> Self {
        Self::identity()
    }
}

/// World-space transform, computed by the engine. Never written by gameplay.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[serde(default)]
pub struct WorldTransform3D {
    pub(crate) position: Vector3,
    pub(crate) rotation: Quaternion,
    pub(crate) scale: Vector3,
}

impl WorldTransform3D {
    pub const fn identity() -> Self {
        Self {
            position: Vector3::ZERO,
            rotation: Quaternion::IDENTITY,
            scale: Vector3::ONE,
        }
    }

    pub(crate) const fn from_parts(position: Vector3, rotation: Quaternion, scale: Vector3) -> Self {
        Self {
            position,
            rotation,
            scale,
        }
    }

    pub const fn position(&self) -> Vector3 {
        self.position
    }

    pub const fn rotation(&self) -> Quaternion {
        self.rotation
    }

    pub const fn scale(&self) -> Vector3 {
        self.scale
    }

    /// Combine this world-space transform (treated as a parent) with a child's
    /// local-space transform to produce the child's world-space transform.
    ///
    /// This is the same composition transform propagation applies, exposed so
    /// callers outside this crate (e.g. the scripting read-through overlay) can
    /// recompute a world transform from an overlaid local transform without
    /// duplicating the affine math.
    pub fn combined_with_local(&self, child: &Transform3D) -> WorldTransform3D {
        combine(self, child)
    }

    /// The world-space direction of the local +Z axis.
    pub fn forward(&self) -> Vector3 {
        Vector3::UNIT_Z.transform_by_quaternion(self.rotation)
    }

    /// The world-space direction of the local +X axis.
    pub fn right(&self) -> Vector3 {
        Vector3::UNIT_X.transform_by_quaternion(self.rotation)
    }

    /// The world-space direction of the local +Y axis.
    pub fn up(&self) -> Vector3 {
        Vector3::UNIT_Y.transform_by_quaternion(self.rotation)
    }

    /// Carry `point` from this transform's local space into world space.
    pub fn transform_point(&self, point: Vector3) -> Vector3 {
        (point * self.scale).transform_by_quaternion(self.rotation) + self.position
    }

    /// Carry `point` from world space into this transform's local space. An
    /// axis this transform scales to zero maps to zero.
    pub fn inverse_transform_point(&self, point: Vector3) -> Vector3 {
        divide_or_zero(
            (point - self.position).transform_by_quaternion(self.rotation.inverse()),
            self.scale,
        )
    }

    /// Rotate `direction` from this transform's local space into world space,
    /// ignoring position and scale.
    pub fn transform_direction(&self, direction: Vector3) -> Vector3 {
        direction.transform_by_quaternion(self.rotation)
    }

    /// Rotate `direction` from world space into this transform's local space,
    /// ignoring position and scale.
    pub fn inverse_transform_direction(&self, direction: Vector3) -> Vector3 {
        direction.transform_by_quaternion(self.rotation.inverse())
    }
}

impl Default for WorldTransform3D {
    fn default() -> Self {
        Self::identity()
    }
}

/// Squared distance under which [`Transform3D::look_at`] has no direction to
/// turn toward.
const LOOK_AT_MIN_DISTANCE_SQUARED: f32 = 1e-8;

/// `value / divisor` per axis, with zero wherever the divisor is zero.
fn divide_or_zero(value: Vector3, divisor: Vector3) -> Vector3 {
    let axis = |value: f32, divisor: f32| if divisor == 0.0 { 0.0 } else { value / divisor };
    Vector3::new(
        axis(value.x, divisor.x),
        axis(value.y, divisor.y),
        axis(value.z, divisor.z),
    )
}

/// The rotation that turns +Z onto the unit vector `forward`, keeping +Y as
/// close to world up as it can; world +X stands in for up when `forward` is
/// nearly vertical.
fn rotation_from_forward(forward: Vector3) -> Quaternion {
    let up = if forward.dot(Vector3::UNIT_Y).abs() > 0.999 {
        Vector3::UNIT_X
    } else {
        Vector3::UNIT_Y
    };
    let right = up.cross(forward).normalize();
    let up = forward.cross(right);
    Quat::from_mat3(&Mat3::from_cols(right.to_glam(), up.to_glam(), forward.to_glam())).to_script()
}

fn affine(scale: Vector3, rotation: Quaternion, position: Vector3) -> Affine3A {
    Affine3A::from_scale_rotation_translation(scale.to_glam(), rotation.to_glam(), position.to_glam())
}

/// Combine a parent's world-space transform with a child's local-space transform
/// to produce the child's world-space transform.
pub(crate) fn combine(parent: &WorldTransform3D, child: &Transform3D) -> WorldTransform3D {
    let combined =
        affine(parent.scale, parent.rotation, parent.position) * affine(child.scale, child.rotation, child.position);
    let (scale, rotation, position) = combined.to_scale_rotation_translation();
    WorldTransform3D {
        position: position.to_script(),
        rotation: rotation.to_script(),
        scale: scale.to_script(),
    }
}

/// Push `parent`'s children onto a depth-first stack, first child on top.
fn enqueue_children(world: &World, children: ComponentTypeId, stack: &mut Vec<Entity>, parent: Entity) {
    if let Some(list) = world.get_component_by_id::<Children>(parent, children) {
        stack.reserve(list.0.len());
        stack.extend(list.0.iter().rev().copied());
    }
}

impl World {
    /// Set a local pose without its jump contributing object motion. Later
    /// ordinary writes are measured from this destination. Descendants whose
    /// world pose follows this transform share the reset, and so do the physics
    /// bodies of both.
    pub fn teleport_transform_3d(&mut self, entity: Entity, pose: Transform3D) -> Result<(), TransformTeleportError> {
        self.validate_transform_motion_write(entity)?;
        if let Some(mut local) = self.get_component_mut::<Transform3D>(entity) {
            *local = pose;
        } else {
            self.add_component(entity, pose);
        }
        self.propagate_transforms_3d();
        let mut poses = Vec::new();
        if let Some(global) = self.get_component::<WorldTransform3D>(entity) {
            poses.push((entity, *global));
        }
        let children_tid = ComponentTypeId::of::<Children>();
        let mut stack = Vec::new();
        let mut seen = HashSet::new();
        seen.insert(entity);
        enqueue_children(self, children_tid, &mut stack, entity);
        while let Some(child) = stack.pop() {
            if !seen.insert(child) || self.get_component::<Transform3D>(child).is_none() {
                continue;
            }
            if let Some(global) = self.get_component::<WorldTransform3D>(child) {
                poses.push((child, *global));
            }
            enqueue_children(self, children_tid, &mut stack, child);
        }
        if self.get_resource::<TransformMotionResets>().is_none() {
            self.insert_resource(TransformMotionResets::default());
        }
        self.resource_mut::<TransformMotionResets>().extend(
            poses
                .iter()
                .map(|&(entity, pose)| (entity, affine(pose.scale, pose.rotation, pose.position).into())),
        );
        crate::engine::TransformTeleportHooks::<WorldTransform3D>::run(self, &poses);
        Ok(())
    }

    /// Propagate Transform3D components through the hierarchy to compute
    /// WorldTransform3D components.
    ///
    /// Starts from changed local transforms and parent assignments. Clean
    /// roots and unrelated child links are not visited. A node whose parent
    /// carries no 3D transform is a root.
    pub fn propagate_transforms_3d(&mut self) {
        crate::transform_propagation::propagate::<Space3D>(self);
    }
}

/// The 3D transform pair, for the propagation shared with 2D.
pub(crate) struct Space3D;

impl TransformSpace for Space3D {
    type Local = Transform3D;
    type Global = WorldTransform3D;

    fn root(local: &Transform3D) -> WorldTransform3D {
        local.to_world()
    }

    fn combine(parent: &WorldTransform3D, local: &Transform3D) -> WorldTransform3D {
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
