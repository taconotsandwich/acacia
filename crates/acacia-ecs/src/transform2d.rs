//! 2D transform components and propagation.
//!
//! Parallel to [`crate::transform`] (3D) but with `Vec2` positions, scalar
//! rotation in radians, and `glam::Affine2` for composition. Entities with
//! `Transform2D` live in disjoint archetypes from entities with the 3D
//! `Transform3D`, so [`World::propagate_transforms_2d`] and
//! [`World::propagate_transforms`] never touch the same entity and can be
//! scheduled in parallel.
//!
//! The Acacia engine uses `+Y up` (matches the 3D side). Rotation is in
//! radians in both Rust and C#, with `0` pointing along local `+X`.

use alloc::vec::Vec;

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{ComponentTypeId, Entity, Matrix3x2, Vector2};
use acacia_derive::Component;
use glam::{Affine2, Mat4, Quat, Vec2, Vec3};
use hashbrown::HashSet;

use crate::change_detection::{ChangeCursor, ChangeReader};
use crate::hierarchy::Children;
use crate::transform_propagation::TransformSpace;
use crate::world::World;
use crate::{TransformMotionResets, TransformTeleportError};

/// Parent-relative 2D transform, written by gameplay code.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[serde(default)]
pub struct Transform2D {
    pub(crate) position: Vector2,
    /// Rotation in radians, where `0` points along local `+X`.
    pub(crate) rotation: f32,
    pub(crate) scale: Vector2,
}

impl Transform2D {
    pub const fn identity() -> Self {
        Self {
            position: Vector2::ZERO,
            rotation: 0.0,
            scale: Vector2::ONE,
        }
    }

    pub const fn local_position(&self) -> Vector2 {
        self.position
    }

    pub fn set_local_position(&mut self, position: Vector2) {
        self.position = position;
    }

    pub const fn with_local_position(mut self, position: Vector2) -> Self {
        self.position = position;
        self
    }

    pub const fn local_rotation(&self) -> f32 {
        self.rotation
    }

    pub fn set_local_rotation(&mut self, rotation: f32) {
        self.rotation = rotation;
    }

    pub const fn with_local_rotation(mut self, rotation: f32) -> Self {
        self.rotation = rotation;
        self
    }

    pub const fn local_scale(&self) -> Vector2 {
        self.scale
    }

    pub fn set_local_scale(&mut self, scale: Vector2) {
        self.scale = scale;
    }

    pub const fn with_local_scale(mut self, scale: Vector2) -> Self {
        self.scale = scale;
        self
    }

    /// The matrix of this local transform: it scales first, then rotates, then
    /// moves.
    pub fn to_matrix(&self) -> Matrix3x2 {
        self.affine().to_script()
    }

    pub(crate) fn affine(&self) -> Affine2 {
        Affine2::from_scale_angle_translation(self.scale.to_glam(), self.rotation, self.position.to_glam())
    }

    /// Promote a local transform to a global transform verbatim (no parent).
    pub fn to_world(&self) -> WorldTransform2D {
        WorldTransform2D {
            position: self.position,
            rotation: self.rotation,
            scale: self.scale,
        }
    }

    /// Move by `offset` in the parent's space, the frame the local position
    /// is in.
    pub fn move_local(&mut self, offset: Vector2) {
        self.position += offset;
    }

    /// Move by `offset` in world space, under a parent whose world transform
    /// is `parent` ([`WorldTransform2D::identity`] for a root).
    pub fn move_world(&mut self, parent: &WorldTransform2D, offset: Vector2) {
        let world = parent.transform_point(self.position) + offset;
        self.position = parent.inverse_transform_point(world);
    }

    /// Add `angle` (in radians) to the local rotation, in the parent's space.
    pub fn rotate_local(&mut self, angle: f32) {
        self.rotation += angle;
    }

    /// Apply `angle` (in radians) in world space, under a parent whose world
    /// transform is `parent`.
    pub fn rotate_world(&mut self, parent: &WorldTransform2D, angle: f32) {
        let world = parent.rotation + self.rotation + angle;
        self.rotation = world - parent.rotation;
    }

    /// Turn so the local +X axis (the direction of rotation 0) points at
    /// `target` in world space, under a parent whose world transform is
    /// `parent` ([`WorldTransform2D::identity`] for a root). A target closer
    /// than `1e-4` leaves the rotation as it is.
    pub fn look_at(&mut self, parent: &WorldTransform2D, target: Vector2) {
        let direction = target - parent.transform_point(self.position);
        if direction.length_squared() < LOOK_AT_MIN_DISTANCE_SQUARED {
            return;
        }
        self.rotation = direction.to_glam().to_angle() - parent.rotation;
    }

    /// Place this node at the world position `position`, under a parent whose
    /// world transform is `parent`.
    pub fn set_world_position(&mut self, parent: &WorldTransform2D, position: Vector2) {
        self.position = parent.inverse_transform_point(position);
    }

    /// Give this node the world rotation `rotation` (in radians), under a
    /// parent whose world transform is `parent`.
    pub fn set_world_rotation(&mut self, parent: &WorldTransform2D, rotation: f32) {
        self.rotation = rotation - parent.rotation;
    }

    /// Give this node the world scale `scale`, under a parent whose world
    /// transform is `parent`. An axis the parent scales to zero gets zero.
    pub fn set_world_scale(&mut self, parent: &WorldTransform2D, scale: Vector2) {
        self.scale = divide_or_zero(scale, parent.scale);
    }

    /// Give this node the world pose `pose`, under a parent whose world
    /// transform is `parent` ([`WorldTransform2D::identity`] for a root).
    ///
    /// The local pose is the parent's inverse affine applied to the pose, so
    /// propagation lands the node back on it; each flip stays on the axis
    /// that carries it (see [`decompose_affine_2d`]). A parent of non-uniform
    /// scale turned against the pose would need a shear no local pose holds,
    /// and gets the nearest one. A parent whose affine cannot be inverted
    /// leaves the local pose as it is.
    pub fn set_world_pose(&mut self, parent: &WorldTransform2D, pose: &WorldTransform2D) {
        let parent_affine = parent.affine();
        if !parent_affine.is_finite() || parent_affine.matrix2.determinant() == 0.0 {
            return;
        }
        let flip_y = (parent.scale.y < 0.0) != (pose.scale.y < 0.0);
        let (scale, rotation, position) = decompose_affine_2d(parent_affine.inverse() * pose.affine(), flip_y);
        self.position = position.to_script();
        self.rotation = rotation;
        self.scale = scale.to_script();
    }
}

impl Default for Transform2D {
    fn default() -> Self {
        Self::identity()
    }
}

/// World-space 2D transform, computed by the engine. Never written by gameplay.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[serde(default)]
pub struct WorldTransform2D {
    pub(crate) position: Vector2,
    pub(crate) rotation: f32,
    pub(crate) scale: Vector2,
}

impl WorldTransform2D {
    pub const fn identity() -> Self {
        Self {
            position: Vector2::ZERO,
            rotation: 0.0,
            scale: Vector2::ONE,
        }
    }

    pub(crate) const fn from_parts(position: Vector2, rotation: f32, scale: Vector2) -> Self {
        Self {
            position,
            rotation,
            scale,
        }
    }

    pub const fn position(&self) -> Vector2 {
        self.position
    }

    pub const fn rotation(&self) -> f32 {
        self.rotation
    }

    pub const fn scale(&self) -> Vector2 {
        self.scale
    }

    /// The matrix of this world transform: it scales first, then rotates, then
    /// moves.
    pub fn to_matrix(&self) -> Matrix3x2 {
        self.affine().to_script()
    }

    pub(crate) fn affine(&self) -> Affine2 {
        Affine2::from_scale_angle_translation(self.scale.to_glam(), self.rotation, self.position.to_glam())
    }

    /// Combine this world-space transform (treated as a parent) with a child's
    /// local-space transform to produce the child's world-space transform.
    ///
    /// This is the same composition transform propagation applies (see
    /// [`combine_2d`]), exposed so callers outside this crate (e.g. the
    /// scripting read-through overlay) can recompute a world transform from an
    /// overlaid local transform without duplicating the affine math.
    pub fn combined_with_local(&self, child: &Transform2D) -> WorldTransform2D {
        combine_2d(self, child)
    }

    /// The world-space direction of the local +X axis (direction of rotation 0).
    pub fn right(&self) -> Vector2 {
        Vec2::from_angle(self.rotation).to_script()
    }

    /// The world-space direction of the local +Y axis.
    pub fn up(&self) -> Vector2 {
        Vec2::from_angle(self.rotation).perp().to_script()
    }

    /// Carry `point` from this transform's local space into world space.
    pub fn transform_point(&self, point: Vector2) -> Vector2 {
        rotate(self.rotation, point * self.scale) + self.position
    }

    /// Carry `point` from world space into this transform's local space. An
    /// axis this transform scales to zero maps to zero.
    pub fn inverse_transform_point(&self, point: Vector2) -> Vector2 {
        divide_or_zero(rotate(-self.rotation, point - self.position), self.scale)
    }

    /// Rotate `direction` from this transform's local space into world space,
    /// ignoring position and scale.
    pub fn transform_direction(&self, direction: Vector2) -> Vector2 {
        rotate(self.rotation, direction)
    }

    /// Rotate `direction` from world space into this transform's local space,
    /// ignoring position and scale.
    pub fn inverse_transform_direction(&self, direction: Vector2) -> Vector2 {
        rotate(-self.rotation, direction)
    }
}

/// Squared distance under which [`Transform2D::look_at`] has no direction to
/// turn toward.
const LOOK_AT_MIN_DISTANCE_SQUARED: f32 = 1e-8;

/// `value / divisor` per axis, with zero wherever the divisor is zero.
fn divide_or_zero(value: Vector2, divisor: Vector2) -> Vector2 {
    let axis = |value: f32, divisor: f32| if divisor == 0.0 { 0.0 } else { value / divisor };
    Vector2::new(axis(value.x, divisor.x), axis(value.y, divisor.y))
}

/// `vector` turned by `angle` radians.
fn rotate(angle: f32, vector: Vector2) -> Vector2 {
    Vec2::from_angle(angle).rotate(vector.to_glam()).to_script()
}

impl Default for WorldTransform2D {
    fn default() -> Self {
        Self::identity()
    }
}

/// Blend `previous` toward `current` by `alpha` in `[0, 1]`, taking the
/// shortest angular arc across the `+/- PI` wrap boundary.
pub(crate) fn blend_2d(previous: &WorldTransform2D, current: &WorldTransform2D, alpha: f32) -> WorldTransform2D {
    if !alpha.is_finite() {
        return *current;
    }
    let t = alpha.clamp(0.0, 1.0);
    if *previous == *current || t >= 1.0 {
        return *current;
    }
    if t <= 0.0 {
        return *previous;
    }
    let position = previous.position.lerp(current.position, t);
    let scale = previous.scale.lerp(current.scale, t);
    let delta_rot = Vec2::from_angle(current.rotation - previous.rotation).to_angle();
    let rotation = previous.rotation + delta_rot * t;
    WorldTransform2D {
        position,
        rotation,
        scale,
    }
}

/// Decompose a 2D affine into `(scale, angle, translation)`, the inverse
/// of [`Affine2::from_scale_angle_translation`].
///
/// A rotation and scale decompose two ways, `(scale, angle)` and
/// `(-scale, angle + PI)`. glam's `to_scale_angle_translation` always
/// puts a flip on x, so a y flip comes back as an x flip plus a half
/// turn. This keeps the flip on the axis that carries it: `scale.y` is
/// negative when `flip_y` is set, and `scale.x` takes the sign the
/// determinant leaves.
pub fn decompose_affine_2d(affine: Affine2, flip_y: bool) -> (Vec2, f32, Vec2) {
    let matrix = affine.matrix2;
    let y_sign = if flip_y { -1.0 } else { 1.0 };
    let x_sign = if matrix.determinant() < 0.0 { -y_sign } else { y_sign };
    let y_axis = matrix.y_axis * y_sign;
    (
        Vec2::new(matrix.x_axis.length() * x_sign, matrix.y_axis.length() * y_sign),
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
pub(crate) fn combine_2d(parent: &WorldTransform2D, child: &Transform2D) -> WorldTransform2D {
    let flip_y = (parent.scale.y < 0.0) != (child.scale.y < 0.0);
    let (scale, rotation, position) = decompose_affine_2d(parent.affine() * child.affine(), flip_y);
    WorldTransform2D {
        position: position.to_script(),
        rotation,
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
    /// Set a local 2D pose without its jump contributing object motion or
    /// physics interpolation. Later ordinary writes are measured from this
    /// destination. Descendants whose world pose follows this transform share
    /// the reset.
    pub fn teleport_transform_2d(&mut self, entity: Entity, pose: Transform2D) -> Result<(), TransformTeleportError> {
        self.validate_transform_motion_write(entity)?;
        if let Some(mut local) = self.get_component_mut::<Transform2D>(entity) {
            *local = pose;
        } else {
            self.add_component(entity, pose);
        }
        self.propagate_transforms_2d();
        let mut poses = Vec::new();
        if let Some(global) = self.get_component::<WorldTransform2D>(entity) {
            poses.push((entity, *global));
        }
        let children_tid = ComponentTypeId::of::<Children>();
        let mut stack = Vec::new();
        let mut seen = HashSet::new();
        seen.insert(entity);
        enqueue_children(self, children_tid, &mut stack, entity);
        while let Some(child) = stack.pop() {
            if !seen.insert(child) || self.get_component::<Transform2D>(child).is_none() {
                continue;
            }
            if let Some(global) = self.get_component::<WorldTransform2D>(child) {
                poses.push((child, *global));
            }
            enqueue_children(self, children_tid, &mut stack, child);
        }
        if self.get_resource::<TransformMotionResets>().is_none() {
            self.insert_resource(TransformMotionResets::default());
        }
        self.resource_mut::<TransformMotionResets>()
            .extend(poses.iter().map(|&(entity, pose)| {
                (
                    entity,
                    Mat4::from_scale_rotation_translation(
                        Vec3::new(pose.scale.x, pose.scale.y, 1.0),
                        Quat::from_rotation_z(pose.rotation),
                        Vec3::new(pose.position.x, pose.position.y, 0.0),
                    ),
                )
            }));
        crate::engine::TransformTeleportHooks::<WorldTransform2D>::run(self, &poses);
        Ok(())
    }

    /// Propagate `Transform2D`s through the hierarchy to compute
    /// `WorldTransform2D`s.
    ///
    /// Mirrors [`World::propagate_transforms`] (3D): starts from changed local
    /// transforms and parent assignments, without visiting clean roots or
    /// unrelated child links. A node whose parent carries no 2D transform is a
    /// root.
    pub fn propagate_transforms_2d(&mut self) {
        crate::transform_propagation::propagate::<Space2D>(self);
    }
}

/// The 2D transform pair, for the propagation shared with 3D.
pub(crate) struct Space2D;

impl TransformSpace for Space2D {
    type Local = Transform2D;
    type Global = WorldTransform2D;

    fn root(local: &Transform2D) -> WorldTransform2D {
        local.to_world()
    }

    fn combine(parent: &WorldTransform2D, local: &Transform2D) -> WorldTransform2D {
        combine_2d(parent, local)
    }

    fn changes(world: &World) -> ChangeReader {
        world.transform_2d_changes
    }

    fn advance(world: &mut World, cursor: ChangeCursor) {
        world.transform_2d_changes.advance_to(cursor);
    }
}

#[cfg(test)]
#[path = "tests/transform2d/dirty_flag_tests/mod.rs"]
mod dirty_flag_tests;
#[cfg(test)]
#[path = "tests/transform2d/mod.rs"]
mod tests;
