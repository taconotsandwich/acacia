use glam::{Quat, Vec3};
use rapier3d::prelude::*;

use crate::conversions::{isometry_to_rapier, vec3_from_rapier};
use acacia_physics3d::queries::{
    OverlapHit3D, PhysicsHit3D, PhysicsQueryFilter3D, QueryShape3D, QueryTriggerMode3D,
};

use super::RapierBackend3D;

/// Combine two depenetration components on a single axis: keep whichever pushes
/// further from zero, preserving sign. If they disagree in sign, keep the larger
/// magnitude (a deeper overlap on that axis wins).
#[inline]
fn max_toward(a: f32, b: f32) -> f32 {
    if a.abs() >= b.abs() {
        a
    } else {
        b
    }
}

/// Conservative distance from a shape's centre to its surface along `dir`,
/// derived from the shape's local AABB. Used by the depenetration fallback to
/// push a fully-engulfed shape entirely clear of a surface (not just its centre).
fn shape_extent_along(shape: &rapier3d::prelude::SharedShape, dir: glam::Vec3) -> f32 {
    let aabb = shape.compute_local_aabb();
    let half = vec3_from_rapier(aabb.half_extents());
    half.x * dir.x.abs() + half.y * dir.y.abs() + half.z * dir.z.abs()
}

impl RapierBackend3D {
    fn query_membership_predicate(mask: u32) -> impl Fn(ColliderHandle, &Collider) -> bool {
        move |_, collider| collider.collision_groups().memberships.bits() & mask != 0
    }

    fn make_query_filter<'a>(
        &self,
        query: PhysicsQueryFilter3D,
        membership: &'a impl Fn(ColliderHandle, &Collider) -> bool,
    ) -> QueryFilter<'a> {
        let mut filter = QueryFilter::default().predicate(membership);

        filter = match query.trigger_mode {
            QueryTriggerMode3D::Ignore => filter.exclude_sensors(),
            QueryTriggerMode3D::Only => filter.exclude_solids(),
            QueryTriggerMode3D::UseGlobal | QueryTriggerMode3D::Collide => filter,
        };

        if let Some(entity) = query.ignore_entity {
            if let Some(body) = self.lookup_body(entity) {
                filter = filter.exclude_rigid_body(body);
            }

            if let Some(collider) = self.lookup_collider(entity) {
                filter = filter.exclude_collider(collider);
            }
        }

        filter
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

        match self
            .collider_set
            .get(handle)
            .and_then(|collider| collider.shape().as_trimesh())
        {
            Some(mesh) => !mesh.is_backface(intersection.feature),
            None => true,
        }
    }

    fn query_shape_to_rapier(shape: &QueryShape3D) -> SharedShape {
        match shape {
            QueryShape3D::Sphere { radius } => SharedShape::ball(*radius),
            QueryShape3D::Box { half_extents } => {
                SharedShape::cuboid(half_extents.x, half_extents.y, half_extents.z)
            }
            QueryShape3D::Capsule {
                half_height,
                radius,
            } => SharedShape::capsule_y(*half_height, *radius),
        }
    }

    /// Cast a ray and return the first hit.
    ///
    /// The direction does not need to be normalized; the returned distance and
    /// hit point are always in world-space units regardless of direction length.
    pub fn raycast(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        layer_mask: u32,
    ) -> Option<PhysicsHit3D> {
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
        let query_pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        let ray = Ray::new(
            Vector::new(origin.x, origin.y, origin.z),
            Vector::new(dir_normalized.x, dir_normalized.y, dir_normalized.z),
        );
        query_pipeline
            .intersect_ray(ray, max_distance, true)
            .filter_map(|(handle, _collider, intersection)| {
                if !self.includes_ray_hit(handle, &intersection, query) {
                    return None;
                }

                let entity = self.collider_to_entity.get(&handle)?;
                Some(PhysicsHit3D {
                    entity: *entity,
                    point: origin + dir_normalized * intersection.time_of_impact,
                    normal: vec3_from_rapier(intersection.normal),
                    distance: intersection.time_of_impact,
                })
            })
            .collect()
    }

    /// Cast a ray and return all hits, sorted by distance.
    ///
    /// The direction does not need to be normalized; the returned distances and
    /// hit points are always in world-space units regardless of direction length.
    pub fn raycast_all(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        layer_mask: u32,
    ) -> Vec<PhysicsHit3D> {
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
        hits.sort_by(|a, b| {
            a.distance
                .partial_cmp(&b.distance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        hits
    }

    /// Cast a shape and return the first hit.
    ///
    /// The direction does not need to be normalized; the returned distance and
    /// hit point are always in world-space units regardless of direction length.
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
        let query_pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        let rapier_shape = Self::query_shape_to_rapier(shape);
        let shape_pos = isometry_to_rapier(origin, rotation);
        let shape_vel = Vector::new(dir_normalized.x, dir_normalized.y, dir_normalized.z);
        let options = rapier3d::parry::query::ShapeCastOptions {
            max_time_of_impact: max_distance,
            ..Default::default()
        };
        query_pipeline
            .cast_shape(&shape_pos, shape_vel, rapier_shape.as_ref(), options)
            .and_then(|(handle, hit)| {
                let entity = self.collider_to_entity.get(&handle)?;
                // `normal1` is the outward normal on the world collider (the
                // obstacle), in world space, pointing back toward the cast shape
                // -- matching raycast's surface-normal convention. `normal2` (the
                // cast shape's own outward normal, pointing into the obstacle) is
                // the opposite, and for a downward cast onto a floor it points
                // straight down, which would misclassify the floor as a ceiling
                // in the character controller. Use `normal1`.
                Some(PhysicsHit3D {
                    entity: *entity,
                    point: origin + dir_normalized * hit.time_of_impact,
                    normal: vec3_from_rapier(hit.normal1),
                    distance: hit.time_of_impact,
                })
            })
    }

    /// Compute the minimal translation that pushes a query shape out of any
    /// colliders it currently overlaps.
    ///
    /// For each overlapping collider, a contact query yields the penetration
    /// depth and the world-space separation normal (pointing from the obstacle
    /// toward the query shape). Penetrations shallower than `skin_width` are
    /// ignored so a character resting flush against the ground does not jitter;
    /// only real overlaps contribute. The returned vector points the shape out
    /// of the deepest contact along each axis and has length equal to the
    /// required push-out distance (penetration beyond the skin plus the skin
    /// itself). Returns `Vec3::ZERO` when nothing is penetrated.
    ///
    /// The caller is responsible for capping how much of this translation it
    /// applies per frame so that deep overlaps resolve gradually rather than
    /// teleporting.
    pub fn depenetration(
        &self,
        shape: &QueryShape3D,
        origin: Vec3,
        rotation: Quat,
        skin_width: f32,
        layer_mask: u32,
    ) -> Vec3 {
        use rapier3d::parry::query::contact;

        let membership = Self::query_membership_predicate(layer_mask);
        let filter = self.make_query_filter(
            PhysicsQueryFilter3D::from_layer_mask(layer_mask),
            &membership,
        );
        let query_pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        let rapier_shape = Self::query_shape_to_rapier(shape);
        let shape_pos = isometry_to_rapier(origin, rotation);

        // Gather candidate colliders straight from the broad-phase BVH by AABB
        // overlap, then resolve each with an exact contact query. We deliberately
        // do NOT route through `intersect_shape`: its boolean intersection test
        // is unreliable for a convex shape fully engulfed in a large collider
        // (e.g. a character spawned deep inside solid ground), whereas the
        // contact query's GJK/EPA reports the penetration robustly in that case.
        let shape_aabb = rapier_shape.compute_aabb(&shape_pos);

        // Accumulate the push-out as the per-axis maximum of each contact's
        // correction. Summing instead would double-count shared corners (e.g.
        // two floor triangles under a box), overshooting the shape upward.
        let mut push = Vec3::ZERO;
        let leaves = query_pipeline
            .bvh
            .leaves(|node: &rapier3d::parry::partitioning::BvhNode| {
                node.aabb().intersects(&shape_aabb)
            });
        for leaf in leaves {
            let Some((collider, handle)) = query_pipeline.colliders.get_unknown_gen(leaf) else {
                continue;
            };
            if !query_pipeline
                .filter
                .test(query_pipeline.bodies, handle, collider)
            {
                continue;
            }

            let Ok(Some(contact)) = contact(
                &shape_pos,
                rapier_shape.as_ref(),
                collider.position(),
                collider.shape(),
                0.0,
            ) else {
                continue;
            };

            // `dist < 0` is penetration depth.
            let penetration = -contact.dist;
            // `normal1` points from the character toward the obstacle, so the
            // separation direction is its negation.
            let mut separation = vec3_from_rapier(-contact.normal1);

            let (dir, push_dist) = if penetration > skin_width {
                // Reliable contact: push fully out and leave a skin-width gap so
                // the swept move-and-slide that follows has clearance, rather
                // than immediately re-detecting a zero-distance contact.
                let dir = separation.normalize_or_zero();
                (dir, penetration + skin_width)
            } else {
                // The contact query degenerates (reports a near-zero distance)
                // when the convex character is engulfed deep inside a much larger
                // solid -- EPA cannot recover the penetration depth there. Fall
                // back to projecting the shape centre onto the collider: if the
                // centre is inside, the projection gives the nearest surface
                // point, and we step the character toward it. This is capped per
                // frame by the caller and converges over a few frames until the
                // shape straddles the surface and the contact query takes over.
                // `solid = false` so an interior query point projects to the
                // nearest boundary (with `is_inside = true`) instead of returning
                // the point itself.
                let projection = collider.shape().project_point(
                    collider.position(),
                    crate::conversions::vec3_to_rapier(origin),
                    false,
                );
                if !projection.is_inside {
                    continue;
                }
                let to_surface = vec3_from_rapier(projection.point) - origin;
                separation = to_surface;
                let dir = separation.normalize_or_zero();
                if dir == Vec3::ZERO {
                    continue;
                }
                // Move the whole shape clear: the centre must travel the distance
                // to the surface PLUS the shape's own extent along the push
                // direction (so the trailing side clears too), plus a skin gap.
                // The per-frame cap keeps this gradual; once the shape pokes out,
                // the precise contact branch above takes over.
                let extent = shape_extent_along(&rapier_shape, dir);
                (dir, to_surface.length() + extent + skin_width)
            };

            if dir == Vec3::ZERO {
                continue;
            }
            let correction = dir * push_dist;
            // Combine per axis by keeping whichever component pushes further in
            // its own direction; this resolves the deepest overlap on each axis
            // without summing shared corrections.
            push = Vec3::new(
                max_toward(push.x, correction.x),
                max_toward(push.y, correction.y),
                max_toward(push.z, correction.z),
            );
        }
        push
    }

    /// Find all colliders overlapping a sphere.
    pub fn overlap_sphere(&self, center: Vec3, radius: f32, layer_mask: u32) -> Vec<OverlapHit3D> {
        self.overlap_sphere_query(
            center,
            radius,
            PhysicsQueryFilter3D::from_layer_mask(layer_mask),
        )
    }

    pub fn overlap_sphere_query(
        &self,
        center: Vec3,
        radius: f32,
        query: PhysicsQueryFilter3D,
    ) -> Vec<OverlapHit3D> {
        let membership = Self::query_membership_predicate(query.layer_mask);
        let filter = self.make_query_filter(query, &membership);
        let query_pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        let shape = SharedShape::ball(radius);
        let shape_pos = Pose::translation(center.x, center.y, center.z);
        query_pipeline
            .intersect_shape(shape_pos, shape.as_ref())
            .filter_map(|(handle, _)| {
                let entity = self.collider_to_entity.get(&handle)?;
                Some(OverlapHit3D { entity: *entity })
            })
            .collect()
    }

    /// Find all colliders overlapping a box.
    pub fn overlap_box(
        &self,
        center: Vec3,
        half_extents: Vec3,
        rotation: Quat,
        layer_mask: u32,
    ) -> Vec<OverlapHit3D> {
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
        let membership = Self::query_membership_predicate(query.layer_mask);
        let filter = self.make_query_filter(query, &membership);
        let query_pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        let shape = SharedShape::cuboid(half_extents.x, half_extents.y, half_extents.z);
        let shape_pos = isometry_to_rapier(center, rotation);
        query_pipeline
            .intersect_shape(shape_pos, shape.as_ref())
            .filter_map(|(handle, _)| {
                let entity = self.collider_to_entity.get(&handle)?;
                Some(OverlapHit3D { entity: *entity })
            })
            .collect()
    }

    /// Find all colliders overlapping a capsule.
    pub fn overlap_capsule_query(
        &self,
        center: Vec3,
        half_height: f32,
        radius: f32,
        rotation: Quat,
        query: PhysicsQueryFilter3D,
    ) -> Vec<OverlapHit3D> {
        let membership = Self::query_membership_predicate(query.layer_mask);
        let filter = self.make_query_filter(query, &membership);
        let query_pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        let shape = SharedShape::capsule_y(half_height, radius);
        let shape_pos = isometry_to_rapier(center, rotation);
        query_pipeline
            .intersect_shape(shape_pos, shape.as_ref())
            .filter_map(|(handle, _)| {
                let entity = self.collider_to_entity.get(&handle)?;
                Some(OverlapHit3D { entity: *entity })
            })
            .collect()
    }

    /// Find all colliders containing a point.
    pub fn point_inside(&self, point: Vec3, layer_mask: u32) -> Vec<OverlapHit3D> {
        let membership = Self::query_membership_predicate(layer_mask);
        let filter = QueryFilter::default().predicate(&membership);
        let query_pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        let pt = Vector::new(point.x, point.y, point.z);
        query_pipeline
            .intersect_point(pt)
            .filter_map(|(handle, _)| {
                let entity = self.collider_to_entity.get(&handle)?;
                Some(OverlapHit3D { entity: *entity })
            })
            .collect()
    }
}

#[cfg(kani)]
#[path = "../proofs/query.rs"]
mod proofs;
