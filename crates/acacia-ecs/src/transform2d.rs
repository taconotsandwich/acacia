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

use acacia_derive::Component;
use glam::{Affine2, Vec2};

use crate::change_detection::{ChangeCursor, ChangeReader};
use crate::transform_propagation::TransformSpace;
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
        crate::transform_propagation::propagate::<Space2D>(self);
    }
}

/// The 2D transform pair, for the propagation shared with 3D.
struct Space2D;

impl TransformSpace for Space2D {
    type Local = LocalTransform2D;
    type Global = GlobalTransform2D;

    fn root(local: &LocalTransform2D) -> GlobalTransform2D {
        local.to_global()
    }

    fn combine(parent: &GlobalTransform2D, local: &LocalTransform2D) -> GlobalTransform2D {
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
