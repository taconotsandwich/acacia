//! `rapier3d` specialization of the shared [`RapierCore`] simulation core.

use acacia_core::{Quaternion, Vector3};
use rapier3d::math::{Pose, Rotation, Vector};
use rapier3d::prelude::SharedShape;

use crate::common::max_toward;

#[inline]
pub fn vec3_to_rapier(v: Vector3) -> Vector {
    Vector::new(v.x, v.y, v.z)
}

#[inline]
pub fn vec3_from_rapier(v: Vector) -> Vector3 {
    Vector3::new(v.x, v.y, v.z)
}

#[inline]
pub fn quat_to_rapier(q: Quaternion) -> Rotation {
    Rotation::from_xyzw(q.x, q.y, q.z, q.w)
}

#[inline]
pub fn quat_from_rapier(r: Rotation) -> Quaternion {
    Quaternion::new(r.x, r.y, r.z, r.w)
}

#[inline]
pub fn isometry_to_rapier(pos: Vector3, rot: Quaternion) -> Pose {
    Pose::from_parts(vec3_to_rapier(pos), quat_to_rapier(rot))
}

#[inline]
pub fn isometry_from_rapier(pose: &Pose) -> (Vector3, Quaternion) {
    (vec3_from_rapier(pose.translation), quat_from_rapier(pose.rotation))
}

fn shape_extent_along_3d(shape: &SharedShape, dir: Vector3) -> f32 {
    let aabb = shape.compute_local_aabb();
    let half = vec3_from_rapier(aabb.half_extents());
    half.x * dir.x.abs() + half.y * dir.y.abs() + half.z * dir.z.abs()
}

fn combine_push_3d(push: Vector3, correction: Vector3) -> Vector3 {
    Vector3::new(
        max_toward(push.x, correction.x),
        max_toward(push.y, correction.y),
        max_toward(push.z, correction.z),
    )
}

crate::define_rapier_core_impl!(
    rapier3d,
    Vector3,
    vec3_to_rapier,
    vec3_from_rapier,
    Vector3,
    Vector3::ZERO,
    |p: &rapier3d::parry::query::TrackedContact<rapier3d::geometry::ContactData>| vec3_from_rapier(
        p.data.warmstart_tangent_world
    ),
    |acc: &mut Vector3, val: Vector3| *acc += val,
    |impulse: Vector3| -impulse
);

crate::define_rapier_queries_impl!(
    rapier3d,
    Vector3,
    vec3_to_rapier,
    vec3_from_rapier,
    combine_push_3d,
    shape_extent_along_3d
);
