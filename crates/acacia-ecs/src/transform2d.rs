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
//! radians on the Rust side; C# wrappers convert to/from degrees.

use acacia_derive::Component;
use glam::{Affine2, Vec2};

use crate::change_detection::{ChangeCursor, ChangeReader};
use crate::transform_propagation::TransformSpace;
use crate::world::World;

/// Parent-relative 2D transform, written by gameplay code.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Component)]
#[serde(default)]
pub struct Transform2D {
    pub(crate) position: Vec2,
    /// Rotation in radians. C# bindings expose this as degrees.
    pub(crate) rotation: f32,
    pub(crate) scale: Vec2,
}

impl Transform2D {
    pub const fn identity() -> Self {
        Self {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    pub const fn local_position(&self) -> Vec2 {
        self.position
    }

    pub fn set_local_position(&mut self, position: Vec2) {
        self.position = position;
    }

    pub const fn with_local_position(mut self, position: Vec2) -> Self {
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

    pub const fn local_scale(&self) -> Vec2 {
        self.scale
    }

    pub fn set_local_scale(&mut self, scale: Vec2) {
        self.scale = scale;
    }

    pub const fn with_local_scale(mut self, scale: Vec2) -> Self {
        self.scale = scale;
        self
    }

    /// Build the 2x3 affine matrix for this local transform.
    pub fn affine(&self) -> Affine2 {
        Affine2::from_scale_angle_translation(self.scale, self.rotation, self.position)
    }

    /// Promote a local transform to a global transform verbatim (no parent).
    pub fn to_world(&self) -> WorldTransform2D {
        WorldTransform2D {
            position: self.position,
            rotation: self.rotation,
            scale: self.scale,
        }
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
        self.position = position;
        self.rotation = rotation;
        self.scale = scale;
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
    pub(crate) position: Vec2,
    pub(crate) rotation: f32,
    pub(crate) scale: Vec2,
}

impl WorldTransform2D {
    pub const fn identity() -> Self {
        Self {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    pub(crate) const fn from_parts(position: Vec2, rotation: f32, scale: Vec2) -> Self {
        Self {
            position,
            rotation,
            scale,
        }
    }

    pub const fn position(&self) -> Vec2 {
        self.position
    }

    pub const fn rotation(&self) -> f32 {
        self.rotation
    }

    pub const fn scale(&self) -> Vec2 {
        self.scale
    }

    /// Build the 2x3 affine matrix for this global transform.
    pub fn affine(&self) -> Affine2 {
        Affine2::from_scale_angle_translation(self.scale, self.rotation, self.position)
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
        position,
        rotation,
        scale,
    }
}

impl World {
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
