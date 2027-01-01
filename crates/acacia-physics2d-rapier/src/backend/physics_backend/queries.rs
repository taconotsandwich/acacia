use acacia_core::Vector2;
use acacia_physics_rapier::dim2::{pose_from_pos_angle, vec2_from_rapier, vec2_to_rapier};
use acacia_physics2d::components::ColliderShape2D;
use acacia_physics2d::queries::{PhysicsHit2D, PhysicsOverlap2D, PhysicsQueryFilter2D};
use rapier2d::parry::query::ShapeCastOptions;
use rapier2d::prelude::{Ball, Cuboid, Ray};

use super::super::RapierBackend2D;
use super::super::builders::build_rapier_shape;

/// Shorter than this, a cast direction points nowhere and hits nothing.
const MIN_DIRECTION_LENGTH: f32 = 1e-10;

/// `direction` at length one, so that a cast measures distances in metres.
fn unit_direction(direction: Vector2) -> Option<Vector2> {
    let length = direction.length();
    (length >= MIN_DIRECTION_LENGTH).then(|| direction / length)
}

pub(super) fn raycast(
    backend: &RapierBackend2D,
    origin: Vector2,
    direction: Vector2,
    max_distance: f32,
    query: PhysicsQueryFilter2D,
) -> Option<PhysicsHit2D> {
    let direction = unit_direction(direction)?;
    let membership = RapierBackend2D::query_membership_predicate(query);
    let filter = backend.build_query_filter(query, &membership);
    let pipeline = backend.core.query_pipeline(filter);
    let ray = Ray::new(vec2_to_rapier(origin), vec2_to_rapier(direction));
    let (handle, intersection) = pipeline.cast_ray_and_get_normal(&ray, max_distance, true)?;
    let entity = *backend.core.collider_to_entity.get(&handle)?;
    Some(acacia_physics2d::engine::physics_hit_2d(
        entity,
        vec2_from_rapier(ray.point_at(intersection.time_of_impact)),
        vec2_from_rapier(intersection.normal),
        intersection.time_of_impact,
    ))
}

pub(super) fn raycast_all(
    backend: &RapierBackend2D,
    origin: Vector2,
    direction: Vector2,
    max_distance: f32,
    query: PhysicsQueryFilter2D,
) -> Vec<PhysicsHit2D> {
    let Some(direction) = unit_direction(direction) else {
        return Vec::new();
    };
    let membership = RapierBackend2D::query_membership_predicate(query);
    let filter = backend.build_query_filter(query, &membership);
    let pipeline = backend.core.query_pipeline(filter);
    let ray = Ray::new(vec2_to_rapier(origin), vec2_to_rapier(direction));
    let mut hits: Vec<PhysicsHit2D> = pipeline
        .intersect_ray(ray, max_distance, true)
        .filter_map(|(handle, _, intersection)| {
            let entity = backend.core.collider_to_entity.get(&handle).copied()?;
            Some(acacia_physics2d::engine::physics_hit_2d(
                entity,
                vec2_from_rapier(ray.point_at(intersection.time_of_impact)),
                vec2_from_rapier(intersection.normal),
                intersection.time_of_impact,
            ))
        })
        .collect();
    hits.sort_by(|a, b| a.distance.partial_cmp(&b.distance).unwrap_or(std::cmp::Ordering::Equal));
    hits
}

/// First hit of `shape` swept along `direction`; none when the shape has no
/// rapier shape.
pub(super) fn shape_cast(
    backend: &RapierBackend2D,
    shape: &ColliderShape2D,
    origin: Vector2,
    angle: f32,
    direction: Vector2,
    max_distance: f32,
    query: PhysicsQueryFilter2D,
) -> Option<PhysicsHit2D> {
    let direction = unit_direction(direction)?;
    let shape = build_rapier_shape(shape)?;
    let membership = RapierBackend2D::query_membership_predicate(query);
    let filter = backend.build_query_filter(query, &membership);
    let pipeline = backend.core.query_pipeline(filter);
    let pose = pose_from_pos_angle(origin, angle);
    let options = ShapeCastOptions {
        max_time_of_impact: max_distance,
        ..Default::default()
    };
    let (handle, hit) = pipeline.cast_shape(&pose, vec2_to_rapier(direction), &*shape, options)?;
    let entity = backend.core.collider_to_entity.get(&handle).copied()?;
    Some(acacia_physics2d::engine::physics_hit_2d(
        entity,
        vec2_from_rapier(hit.witness1),
        vec2_from_rapier(hit.normal1),
        hit.time_of_impact,
    ))
}

/// Push that moves `shape` out of the colliders it overlaps; zero when the
/// shape has no rapier shape.
pub(super) fn depenetration(
    backend: &RapierBackend2D,
    shape: &ColliderShape2D,
    origin: Vector2,
    angle: f32,
    skin_width: f32,
    query: PhysicsQueryFilter2D,
) -> Vector2 {
    let Some(shared) = build_rapier_shape(shape) else {
        return Vector2::ZERO;
    };
    let membership = RapierBackend2D::query_membership_predicate(query);
    let filter = backend.build_query_filter(query, &membership);
    let pose = pose_from_pos_angle(origin, angle);
    backend.core.depenetrate_bvh(&shared, &pose, origin, skin_width, filter)
}

pub(super) fn overlap_circle(
    backend: &RapierBackend2D,
    center: Vector2,
    radius: f32,
    query: PhysicsQueryFilter2D,
) -> Vec<PhysicsOverlap2D> {
    let membership = RapierBackend2D::query_membership_predicate(query);
    let filter = backend.build_query_filter(query, &membership);
    let pipeline = backend.core.query_pipeline(filter);
    pipeline
        .intersect_shape(pose_from_pos_angle(center, 0.0), &Ball::new(radius))
        .filter_map(|(handle, _)| {
            backend
                .core
                .collider_to_entity
                .get(&handle)
                .copied()
                .map(acacia_physics2d::engine::physics_overlap_2d)
        })
        .collect()
}

pub(super) fn overlap_box(
    backend: &RapierBackend2D,
    center: Vector2,
    half_extents: Vector2,
    angle: f32,
    query: PhysicsQueryFilter2D,
) -> Vec<PhysicsOverlap2D> {
    let membership = RapierBackend2D::query_membership_predicate(query);
    let filter = backend.build_query_filter(query, &membership);
    let pipeline = backend.core.query_pipeline(filter);
    pipeline
        .intersect_shape(
            pose_from_pos_angle(center, angle),
            &Cuboid::new(vec2_to_rapier(half_extents)),
        )
        .filter_map(|(handle, _)| {
            backend
                .core
                .collider_to_entity
                .get(&handle)
                .copied()
                .map(acacia_physics2d::engine::physics_overlap_2d)
        })
        .collect()
}

pub(super) fn point_inside(
    backend: &RapierBackend2D,
    point: Vector2,
    query: PhysicsQueryFilter2D,
) -> Vec<PhysicsOverlap2D> {
    let membership = RapierBackend2D::query_membership_predicate(query);
    let filter = backend.build_query_filter(query, &membership);
    let pipeline = backend.core.query_pipeline(filter);
    pipeline
        .intersect_point(vec2_to_rapier(point))
        .filter_map(|(handle, _)| {
            backend
                .core
                .collider_to_entity
                .get(&handle)
                .copied()
                .map(acacia_physics2d::engine::physics_overlap_2d)
        })
        .collect()
}
