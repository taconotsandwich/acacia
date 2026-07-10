//! glam ↔ rapier2d conversions.
//!
//! rapier2d 0.32 uses glam types directly for its math: `rapier2d::math::Vector`
//! is `glam::Vec2` and `rapier2d::math::Pose` is `glamx::Pose2`. So most
//! "conversions" here are constructors / accessors, not type translation.

use glam::Vec2;
use rapier2d::math::Pose;

#[inline]
pub(crate) fn pose_from_pos_angle(pos: Vec2, angle: f32) -> Pose {
    Pose::new(pos, angle)
}

#[inline]
pub(crate) fn pos_angle_from_pose(pose: &Pose) -> (Vec2, f32) {
    (pose.translation, pose.rotation.angle())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pose_round_trip() {
        let pos = Vec2::new(3.0, 4.0);
        let angle = 1.0_f32;
        let pose = pose_from_pos_angle(pos, angle);
        let (back_pos, back_angle) = pos_angle_from_pose(&pose);
        assert!((pos - back_pos).length() < 1e-5);
        assert!((angle - back_angle).abs() < 1e-5);
    }

    #[test]
    fn pose_zero() {
        let pose = pose_from_pos_angle(Vec2::ZERO, 0.0);
        let (pos, angle) = pos_angle_from_pose(&pose);
        assert_eq!(pos, Vec2::ZERO);
        assert_eq!(angle, 0.0);
    }
}
