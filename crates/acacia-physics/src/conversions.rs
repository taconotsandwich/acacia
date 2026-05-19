use glam::{Quat, Vec3};

/// Convert a glam Vec3 to a Rapier Vector (which is also a glam Vec3 in 0.32).
#[inline]
pub(crate) fn vec3_to_rapier(v: Vec3) -> rapier3d::prelude::Vector {
    rapier3d::prelude::Vector::new(v.x, v.y, v.z)
}

/// Convert a Rapier Vector to a glam Vec3.
#[allow(dead_code)]
#[inline]
pub(crate) fn vec3_from_rapier(v: rapier3d::prelude::Vector) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

/// Convert a glam (Vec3, Quat) to a Rapier Pose.
#[inline]
pub(crate) fn isometry_to_rapier(pos: Vec3, rot: Quat) -> rapier3d::prelude::Pose {
    rapier3d::prelude::Pose::from_parts(pos, rot)
}

/// Convert a Rapier Pose to glam (Vec3, Quat).
#[inline]
pub(crate) fn isometry_from_rapier(pose: &rapier3d::prelude::Pose) -> (Vec3, Quat) {
    (pose.translation, pose.rotation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn vec3_round_trip() {
        let v = Vec3::new(1.0, 2.0, 3.0);
        let rapier_v = vec3_to_rapier(v);
        let back = vec3_from_rapier(rapier_v);
        assert!((v - back).length() < 1e-6);
    }

    #[test]
    fn quat_identity_round_trip() {
        let q = Quat::IDENTITY;
        let pose = isometry_to_rapier(Vec3::ZERO, q);
        let (_, back) = isometry_from_rapier(&pose);
        assert!((q - back).length() < 1e-6);
    }

    #[test]
    fn isometry_round_trip() {
        let pos = Vec3::new(10.0, -5.0, 3.0);
        let rot = Quat::from_rotation_z(1.0).normalize();
        let pose = isometry_to_rapier(pos, rot);
        let (back_pos, back_rot) = isometry_from_rapier(&pose);
        assert!((pos - back_pos).length() < 1e-5);
        assert!((rot - back_rot).length() < 1e-5);
    }

    #[test]
    fn vec3_zero() {
        let v = Vec3::ZERO;
        let rapier_v = vec3_to_rapier(v);
        let back = vec3_from_rapier(rapier_v);
        assert_eq!(back, Vec3::ZERO);
    }

    #[test]
    fn quat_round_trip() {
        let q = Quat::from_rotation_y(FRAC_PI_2);
        let pose = isometry_to_rapier(Vec3::ZERO, q);
        let (_, back) = isometry_from_rapier(&pose);
        assert!((q - back).length() < 1e-5);
    }
}
