use acacia_physics_rapier::dim3::{RapierCore, isometry_to_rapier, vec3_from_rapier, vec3_to_rapier};
use acacia_physics3d::queries::{OverlapHit3D, PhysicsHit3D, PhysicsQueryFilter3D, QueryShape3D, QueryTriggerMode3D};
use glam::{Quat, Vec3};
use rapier3d::prelude::*;

use super::RapierBackend3D;

impl RapierBackend3D {
    fn query_membership_predicate(mask: u32) -> impl Fn(ColliderHandle, &Collider) -> bool {
        RapierCore::query_membership_predicate(mask)
    }

    fn make_query_filter<'a>(
        &self,
        query: PhysicsQueryFilter3D,
        membership: &'a impl Fn(ColliderHandle, &Collider) -> bool,
    ) -> QueryFilter<'a> {
        let exclude_sensors = matches!(query.trigger_mode, QueryTriggerMode3D::Ignore);
        let exclude_solids = matches!(query.trigger_mode, QueryTriggerMode3D::Only);
        self.core
            .build_query_filter(membership, query.ignore_entity, exclude_sensors, exclude_solids)
    }

    fn includes_ray_hit(
        &self,
        handle: ColliderHandle,
        intersection: &RayIntersection,
        query: PhysicsQueryFilter3D,
    ) -> bool {
        if query.hit_backfaces {
            return true;
        }
        match self.core.collider_set.get(handle).and_then(|c| c.shape().as_trimesh()) {
            Some(mesh) => !mesh.is_backface(intersection.feature),
            None => true,
        }
    }

    fn query_shape_to_rapier(shape: &QueryShape3D) -> SharedShape {
        match shape {
            QueryShape3D::Sphere { radius } => SharedShape::ball(*radius),
            QueryShape3D::Box { half_extents } => SharedShape::cuboid(half_extents.x, half_extents.y, half_extents.z),
            QueryShape3D::Capsule { half_height, radius } => SharedShape::capsule_y(*half_height, *radius),
        }
    }

    pub fn raycast(&self, origin: Vec3, direction: Vec3, max_distance: f32, layer_mask: u32) -> Option<PhysicsHit3D> {
        self.raycast_query(
            origin,
            direction,
            max_distance,
            PhysicsQueryFilter3D::from_layer_mask(layer_mask),
        )
    }

    pub fn raycast_query(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        self.raycast_all_query(origin, direction, max_distance, query)
            .into_iter()
            .next()
    }

    fn raycast_all_unsorted_query(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsHit3D> {
        let dir_length = direction.length();
        if dir_length < 1e-10 {
            return Vec::new();
        }
        let dir_normalized = direction / dir_length;
        let membership = Self::query_membership_predicate(query.layer_mask);
        let filter = self.make_query_filter(query, &membership);
        let query_pipeline = self.core.query_pipeline(filter);
        let ray = Ray::new(vec3_to_rapier(origin), vec3_to_rapier(dir_normalized));
        query_pipeline
            .intersect_ray(ray, max_distance, true)
            .filter_map(|(handle, _collider, intersection)| {
                if !self.includes_ray_hit(handle, &intersection, query) {
                    return None;
                }
                let entity = self.core.collider_to_entity.get(&handle)?;
                Some(PhysicsHit3D {
                    entity: *entity,
                    point: origin + dir_normalized * intersection.time_of_impact,
                    normal: vec3_from_rapier(intersection.normal),
                    distance: intersection.time_of_impact,
                })
            })
            .collect()
    }

    pub fn raycast_all(&self, origin: Vec3, direction: Vec3, max_distance: f32, layer_mask: u32) -> Vec<PhysicsHit3D> {
        self.raycast_all_query(
            origin,
            direction,
            max_distance,
            PhysicsQueryFilter3D::from_layer_mask(layer_mask),
        )
    }

    pub fn raycast_all_query(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsHit3D> {
        let mut hits = self.raycast_all_unsorted_query(origin, direction, max_distance, query);
        hits.sort_by(|a, b| a.distance.partial_cmp(&b.distance).unwrap_or(std::cmp::Ordering::Equal));
        hits
    }

    pub fn shapecast(
        &self,
        shape: &QueryShape3D,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        layer_mask: u32,
    ) -> Option<PhysicsHit3D> {
        self.shapecast_query(
            shape,
            origin,
            Quat::IDENTITY,
            direction,
            max_distance,
            PhysicsQueryFilter3D::from_layer_mask(layer_mask),
        )
    }

    pub fn shapecast_query(
        &self,
        shape: &QueryShape3D,
        origin: Vec3,
        rotation: Quat,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        let dir_length = direction.length();
        if dir_length < 1e-10 {
            return None;
        }
        let dir_normalized = direction / dir_length;
        let membership = Self::query_membership_predicate(query.layer_mask);
        let filter = self.make_query_filter(query, &membership);
        let query_pipeline = self.core.query_pipeline(filter);
        let rapier_shape = Self::query_shape_to_rapier(shape);
        let shape_pos = isometry_to_rapier(origin, rotation);
        let options = rapier3d::parry::query::ShapeCastOptions {
            max_time_of_impact: max_distance,
            ..Default::default()
        };
        query_pipeline
            .cast_shape(
                &shape_pos,
                vec3_to_rapier(dir_normalized),
                rapier_shape.as_ref(),
                options,
            )
            .and_then(|(handle, hit)| {
                let entity = self.core.collider_to_entity.get(&handle)?;
                Some(PhysicsHit3D {
                    entity: *entity,
                    point: origin + dir_normalized * hit.time_of_impact,
                    normal: vec3_from_rapier(hit.normal1),
                    distance: hit.time_of_impact,
                })
            })
    }

    pub fn depenetration(
        &self,
        shape: &QueryShape3D,
        origin: Vec3,
        rotation: Quat,
        skin_width: f32,
        layer_mask: u32,
    ) -> Vec3 {
        let membership = Self::query_membership_predicate(layer_mask);
        let filter = self.make_query_filter(PhysicsQueryFilter3D::from_layer_mask(layer_mask), &membership);
        let rapier_shape = Self::query_shape_to_rapier(shape);
        let shape_pos = isometry_to_rapier(origin, rotation);
        self.core
            .depenetrate_bvh(&rapier_shape, &shape_pos, origin, skin_width, filter)
    }

    fn overlap_shape_with(&self, shape_pos: Pose, shape: &dyn Shape, query: PhysicsQueryFilter3D) -> Vec<OverlapHit3D> {
        let membership = Self::query_membership_predicate(query.layer_mask);
        let filter = self.make_query_filter(query, &membership);
        let query_pipeline = self.core.query_pipeline(filter);
        query_pipeline
            .intersect_shape(shape_pos, shape)
            .filter_map(|(handle, _)| {
                self.core
                    .collider_to_entity
                    .get(&handle)
                    .copied()
                    .map(|entity| OverlapHit3D { entity })
            })
            .collect()
    }

    pub fn overlap_sphere(&self, center: Vec3, radius: f32, layer_mask: u32) -> Vec<OverlapHit3D> {
        self.overlap_sphere_query(center, radius, PhysicsQueryFilter3D::from_layer_mask(layer_mask))
    }

    pub fn overlap_sphere_query(&self, center: Vec3, radius: f32, query: PhysicsQueryFilter3D) -> Vec<OverlapHit3D> {
        self.overlap_shape_with(
            Pose::translation(center.x, center.y, center.z),
            &Ball::new(radius),
            query,
        )
    }

    pub fn overlap_box(&self, center: Vec3, half_extents: Vec3, rotation: Quat, layer_mask: u32) -> Vec<OverlapHit3D> {
        self.overlap_box_query(
            center,
            half_extents,
            rotation,
            PhysicsQueryFilter3D::from_layer_mask(layer_mask),
        )
    }

    pub fn overlap_box_query(
        &self,
        center: Vec3,
        half_extents: Vec3,
        rotation: Quat,
        query: PhysicsQueryFilter3D,
    ) -> Vec<OverlapHit3D> {
        self.overlap_shape_with(
            isometry_to_rapier(center, rotation),
            &Cuboid::new(vec3_to_rapier(half_extents)),
            query,
        )
    }

    pub fn overlap_capsule_query(
        &self,
        center: Vec3,
        half_height: f32,
        radius: f32,
        rotation: Quat,
        query: PhysicsQueryFilter3D,
    ) -> Vec<OverlapHit3D> {
        self.overlap_shape_with(
            isometry_to_rapier(center, rotation),
            &Capsule::new_y(half_height, radius),
            query,
        )
    }

    pub fn point_inside(&self, point: Vec3, layer_mask: u32) -> Vec<OverlapHit3D> {
        let membership = Self::query_membership_predicate(layer_mask);
        let filter = QueryFilter::default().predicate(&membership);
        let query_pipeline = self.core.query_pipeline(filter);
        query_pipeline
            .intersect_point(vec3_to_rapier(point))
            .filter_map(|(handle, _)| {
                self.core
                    .collider_to_entity
                    .get(&handle)
                    .copied()
                    .map(|entity| OverlapHit3D { entity })
            })
            .collect()
    }
}

#[cfg(kani)]
#[path = "../proofs/query.rs"]
mod proofs;
