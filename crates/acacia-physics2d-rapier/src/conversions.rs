//! glam ↔ rapier2d conversions.
//!
//! rapier2d's math types are glam types (`rapier2d::math::Vector` is `glam::Vec2`,
//! `rapier2d::math::Pose` is `glamx::Pose2`). As of rapier 0.36 that glam is a
//! different major than the engine's workspace glam, so the two `Vec2` types are
//! distinct even though they are bit-for-bit identical. Every boundary crossing
//! is therefore rebuilt component-wise; the copies preserve exact f32 values.

use glam::Vec2;
use rapier2d::math::{Pose, Vector};

/// Convert a glam Vec2 to a rapier2d Vector.
#[inline]
pub(crate) fn vec2_to_rapier(v: Vec2) -> Vector {
    Vector::new(v.x, v.y)
}

/// Convert a rapier2d Vector to a glam Vec2.
#[inline]
pub(crate) fn vec2_from_rapier(v: Vector) -> Vec2 {
    Vec2::new(v.x, v.y)
}

#[inline]
pub(crate) fn pose_from_pos_angle(pos: Vec2, angle: f32) -> Pose {
    Pose::new(vec2_to_rapier(pos), angle)
}

#[inline]
pub(crate) fn pos_angle_from_pose(pose: &Pose) -> (Vec2, f32) {
    (vec2_from_rapier(pose.translation), pose.rotation.angle())
}

#[cfg(test)]
#[path = "tests/conversions/mod.rs"]
mod tests;
