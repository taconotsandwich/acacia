//! `rapier3d` specialization of the shared [`RapierCore`] simulation core.

use glam::{Quat, Vec3};
use rapier3d::math::{Pose, Rotation, Vector};
use rapier3d::prelude::SharedShape;

use crate::common::max_toward;

#[inline]
pub fn vec3_to_rapier(v: Vec3) -> Vector {
    Vector::new(v.x, v.y, v.z)
}

#[inline]
pub fn vec3_from_rapier(v: Vector) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

#[inline]
pub fn quat_to_rapier(q: Quat) -> Rotation {
    Rotation::from_xyzw(q.x, q.y, q.z, q.w)
}

#[inline]
pub fn quat_from_rapier(r: Rotation) -> Quat {
    Quat::from_xyzw(r.x, r.y, r.z, r.w)
}

#[inline]
pub fn isometry_to_rapier(pos: Vec3, rot: Quat) -> Pose {
    Pose::from_parts(vec3_to_rapier(pos), quat_to_rapier(rot))
}

#[inline]
pub fn isometry_from_rapier(pose: &Pose) -> (Vec3, Quat) {
    (vec3_from_rapier(pose.translation), quat_from_rapier(pose.rotation))
}

fn shape_extent_along_3d(shape: &SharedShape, dir: Vec3) -> f32 {
    let aabb = shape.compute_local_aabb();
    let half = vec3_from_rapier(aabb.half_extents());
    half.x * dir.x.abs() + half.y * dir.y.abs() + half.z * dir.z.abs()
}

fn combine_push_3d(push: Vec3, correction: Vec3) -> Vec3 {
    Vec3::new(
        max_toward(push.x, correction.x),
        max_toward(push.y, correction.y),
        max_toward(push.z, correction.z),
    )
}

crate::define_rapier_core_impl!(
    rapier3d,
    Vec3,
    vec3_to_rapier,
    vec3_from_rapier,
    Vec3,
    Vec3::ZERO,
    |p: &rapier3d::parry::query::TrackedContact<rapier3d::geometry::ContactData>| vec3_from_rapier(
        p.data.warmstart_tangent_world
    ),
    |acc: &mut Vec3, val: Vec3| *acc += val
);

crate::define_rapier_queries_impl!(
    rapier3d,
    Vec3,
    vec3_to_rapier,
    vec3_from_rapier,
    combine_push_3d,
    shape_extent_along_3d
);
