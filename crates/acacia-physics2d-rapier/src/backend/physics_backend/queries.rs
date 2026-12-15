use acacia_physics_rapier::dim2::{pose_from_pos_angle, vec2_from_rapier};
use acacia_physics2d::queries::{PhysicsHit2D, PhysicsOverlap2D, PhysicsQueryFilter2D, QueryShape2D};
use glam::Vec2;
use rapier2d::parry::query::ShapeCastOptions;
use rapier2d::prelude::{Ball, Capsule, Cuboid, Ray, SharedShape};

use super::super::RapierBackend2D;

pub(super) fn raycast(
    backend: &RapierBackend2D,
    origin: Vec2,
    direction: Vec2,
    max_distance: f32,
    query: PhysicsQueryFilter2D,
) -> Option<PhysicsHit2D> {
    let membership = RapierBackend2D::query_membership_predicate(query);
    let filter = backend.build_query_filter(query, &membership);
    let pipeline = backend.core.query_pipeline(filter);
    let to_r = acacia_physics_rapier::dim2::vec2_to_rapier;
    let ray = Ray::new(to_r(origin), to_r(direction));
    let (handle, intersection) = pipeline.cast_ray_and_get_normal(&ray, max_distance, true)?;
    let entity = *backend.core.collider_to_entity.get(&handle)?;
    Some(PhysicsHit2D {
        entity,
        point: vec2_from_rapier(ray.point_at(intersection.time_of_impact)),
        normal: vec2_from_rapier(intersection.normal),
        distance: intersection.time_of_impact,
    })
}

pub(super) fn raycast_all(
    backend: &RapierBackend2D,
    origin: Vec2,
    direction: Vec2,
    max_distance: f32,
    query: PhysicsQueryFilter2D,
) -> Vec<PhysicsHit2D> {
    let membership = RapierBackend2D::query_membership_predicate(query);
    let filter = backend.build_query_filter(query, &membership);
    let pipeline = backend.core.query_pipeline(filter);
    let to_r = acacia_physics_rapier::dim2::vec2_to_rapier;
    let ray = Ray::new(to_r(origin), to_r(direction));
    let mut hits: Vec<PhysicsHit2D> = pipeline
        .intersect_ray(ray, max_distance, true)
        .filter_map(|(handle, _, intersection)| {
            let entity = backend.core.collider_to_entity.get(&handle).copied()?;
            Some(PhysicsHit2D {
                entity,
                point: vec2_from_rapier(ray.point_at(intersection.time_of_impact)),
                normal: vec2_from_rapier(intersection.normal),
                distance: intersection.time_of_impact,
            })
        })
        .collect();
    hits.sort_by(|a, b| a.distance.partial_cmp(&b.distance).unwrap_or(std::cmp::Ordering::Equal));
    hits
}

pub(super) fn shape_cast(
    backend: &RapierBackend2D,
    shape: QueryShape2D,
    origin: Vec2,
    angle: f32,
    direction: Vec2,
    max_distance: f32,
    query: PhysicsQueryFilter2D,
) -> Option<PhysicsHit2D> {
    let membership = RapierBackend2D::query_membership_predicate(query);
    let filter = backend.build_query_filter(query, &membership);
    let pipeline = backend.core.query_pipeline(filter);
    let pose = pose_from_pos_angle(origin, angle);
    let options = ShapeCastOptions {
        max_time_of_impact: max_distance,
        ..Default::default()
    };
    let direction = acacia_physics_rapier::dim2::vec2_to_rapier(direction);
    let (handle, hit) = match shape {
        QueryShape2D::Circle { radius } => pipeline.cast_shape(&pose, direction, &Ball::new(radius), options)?,
        QueryShape2D::Box { half_extents } => pipeline.cast_shape(
            &pose,
            direction,
            &Cuboid::new(acacia_physics_rapier::dim2::vec2_to_rapier(half_extents)),
            options,
        )?,
        QueryShape2D::Capsule { half_height, radius } => {
            pipeline.cast_shape(&pose, direction, &Capsule::new_y(half_height, radius), options)?
        }
    };
    let entity = backend.core.collider_to_entity.get(&handle).copied()?;
    Some(PhysicsHit2D {
        entity,
        point: vec2_from_rapier(hit.witness1),
        normal: vec2_from_rapier(hit.normal1),
        distance: hit.time_of_impact,
    })
}

pub(super) fn depenetration(
    backend: &RapierBackend2D,
    shape: QueryShape2D,
    origin: Vec2,
    angle: f32,
    skin_width: f32,
    query: PhysicsQueryFilter2D,
) -> Vec2 {
    let membership = RapierBackend2D::query_membership_predicate(query);
    let filter = backend.build_query_filter(query, &membership);
    let pose = pose_from_pos_angle(origin, angle);
    let shared: SharedShape = match shape {
        QueryShape2D::Circle { radius } => SharedShape::ball(radius),
        QueryShape2D::Box { half_extents } => SharedShape::cuboid(half_extents.x, half_extents.y),
        QueryShape2D::Capsule { half_height, radius } => SharedShape::capsule_y(half_height, radius),
    };
    backend.core.depenetrate_bvh(&shared, &pose, origin, skin_width, filter)
}

pub(super) fn overlap_circle(
    backend: &RapierBackend2D,
    center: Vec2,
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
                .map(|entity| PhysicsOverlap2D { entity })
        })
        .collect()
}

pub(super) fn overlap_box(
    backend: &RapierBackend2D,
    center: Vec2,
    half_extents: Vec2,
    angle: f32,
    query: PhysicsQueryFilter2D,
) -> Vec<PhysicsOverlap2D> {
    let membership = RapierBackend2D::query_membership_predicate(query);
    let filter = backend.build_query_filter(query, &membership);
    let pipeline = backend.core.query_pipeline(filter);
    pipeline
        .intersect_shape(
            pose_from_pos_angle(center, angle),
            &Cuboid::new(acacia_physics_rapier::dim2::vec2_to_rapier(half_extents)),
        )
        .filter_map(|(handle, _)| {
            backend
                .core
                .collider_to_entity
                .get(&handle)
                .copied()
                .map(|entity| PhysicsOverlap2D { entity })
        })
        .collect()
}

pub(super) fn point_inside(
    backend: &RapierBackend2D,
    point: Vec2,
    query: PhysicsQueryFilter2D,
) -> Vec<PhysicsOverlap2D> {
    let membership = RapierBackend2D::query_membership_predicate(query);
    let filter = backend.build_query_filter(query, &membership);
    let pipeline = backend.core.query_pipeline(filter);
    pipeline
        .intersect_point(acacia_physics_rapier::dim2::vec2_to_rapier(point))
        .filter_map(|(handle, _)| {
            backend
                .core
                .collider_to_entity
                .get(&handle)
                .copied()
                .map(|entity| PhysicsOverlap2D { entity })
        })
        .collect()
}
