use glam::{Quat, Vec3};

// rapier3d's math types (`Vector`, `Rotation`, `Pose`) are glam types re-exported
// through glamx. As of rapier 0.36 that is a different glam major than the
// engine's workspace glam, so the two `Vec3`/`Quat` types are distinct even
// though they are bit-for-bit identical. Every boundary crossing is therefore
// rebuilt component-wise; the copies preserve exact f32 values.

/// Convert a glam Vec3 to a Rapier Vector.
#[inline]
pub(crate) fn vec3_to_rapier(v: Vec3) -> rapier3d::prelude::Vector {
    rapier3d::prelude::Vector::new(v.x, v.y, v.z)
}

/// Convert a Rapier Vector to a glam Vec3.
#[inline]
pub(crate) fn vec3_from_rapier(v: rapier3d::prelude::Vector) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

/// Convert a glam Quat to a Rapier Rotation.
#[inline]
pub(crate) fn quat_to_rapier(q: Quat) -> rapier3d::prelude::Rotation {
    rapier3d::prelude::Rotation::from_xyzw(q.x, q.y, q.z, q.w)
}

/// Convert a Rapier Rotation to a glam Quat.
#[inline]
pub(crate) fn quat_from_rapier(r: rapier3d::prelude::Rotation) -> Quat {
    Quat::from_xyzw(r.x, r.y, r.z, r.w)
}

/// Convert a glam (Vec3, Quat) to a Rapier Pose.
#[inline]
pub(crate) fn isometry_to_rapier(pos: Vec3, rot: Quat) -> rapier3d::prelude::Pose {
    rapier3d::prelude::Pose::from_parts(vec3_to_rapier(pos), quat_to_rapier(rot))
}

/// Convert a Rapier Pose to glam (Vec3, Quat).
#[inline]
pub(crate) fn isometry_from_rapier(pose: &rapier3d::prelude::Pose) -> (Vec3, Quat) {
    (
        vec3_from_rapier(pose.translation),
        quat_from_rapier(pose.rotation),
    )
}

#[cfg(test)]
#[path = "tests/conversions/mod.rs"]
mod tests;
