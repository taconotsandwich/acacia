//! `rapier2d` specialization of the shared [`RapierCore`] simulation core.

use glam::Vec2;
use rapier2d::math::{Pose, Vector};
use rapier2d::prelude::SharedShape;

use crate::common::max_toward;

#[inline]
pub fn vec2_to_rapier(v: Vec2) -> Vector {
    Vector::new(v.x, v.y)
}

#[inline]
pub fn vec2_from_rapier(v: Vector) -> Vec2 {
    Vec2::new(v.x, v.y)
}

#[inline]
pub fn pose_from_pos_angle(pos: Vec2, angle: f32) -> Pose {
    Pose::new(vec2_to_rapier(pos), angle)
}

#[inline]
pub fn pos_angle_from_pose(pose: &Pose) -> (Vec2, f32) {
    (vec2_from_rapier(pose.translation), pose.rotation.angle())
}

fn shape_extent_along_2d(shape: &SharedShape, dir: Vec2) -> f32 {
    let aabb = shape.compute_local_aabb();
    let half = aabb.half_extents();
    half.x * dir.x.abs() + half.y * dir.y.abs()
}

fn combine_push_2d(push: Vec2, correction: Vec2) -> Vec2 {
    Vec2::new(max_toward(push.x, correction.x), max_toward(push.y, correction.y))
}

crate::define_rapier_core_impl!(
    rapier2d,
    Vec2,
    vec2_to_rapier,
    vec2_from_rapier,
    f32,
    0.0_f32,
    |p: &rapier2d::parry::query::TrackedContact<rapier2d::geometry::ContactData>| p.data.warmstart_tangent_impulse[0],
    |acc: &mut f32, val: f32| *acc += val
);

crate::define_rapier_queries_impl!(
    rapier2d,
    Vec2,
    vec2_to_rapier,
    vec2_from_rapier,
    combine_push_2d,
    shape_extent_along_2d
);
