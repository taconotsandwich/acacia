macro_rules! physics_backend_queries {
    () => {
    fn raycast(&self, origin: Vec2, dir: Vec2, max_distance: f32, query: PhysicsQuery2D) -> Option<PhysicsHit2D> {
        let membership = Self::query_membership_predicate(query);
        let filter = self.build_query_filter(query, &membership);
        let pipeline = self.core.query_pipeline(filter);
        let to_r = acacia_physics_rapier::dim2::vec2_to_rapier;
        let ray = Ray::new(to_r(origin), to_r(dir));
        let (handle, intersection) = pipeline.cast_ray_and_get_normal(&ray, max_distance, true)?;
        let entity = *self.core.collider_to_entity.get(&handle)?;
        Some(PhysicsHit2D {
            entity,
            point: vec2_from_rapier(ray.point_at(intersection.time_of_impact)),
            normal: vec2_from_rapier(intersection.normal),
            distance: intersection.time_of_impact,
        })
    }

    fn raycast_all(&self, origin: Vec2, dir: Vec2, max_distance: f32, query: PhysicsQuery2D) -> Vec<PhysicsHit2D> {
        let membership = Self::query_membership_predicate(query);
        let filter = self.build_query_filter(query, &membership);
        let pipeline = self.core.query_pipeline(filter);
        let to_r = acacia_physics_rapier::dim2::vec2_to_rapier;
        let ray = Ray::new(to_r(origin), to_r(dir));
        let mut hits: Vec<PhysicsHit2D> = pipeline
            .intersect_ray(ray, max_distance, true)
            .filter_map(|(handle, _, intersection)| {
                let entity = self.core.collider_to_entity.get(&handle).copied()?;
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

    fn shapecast(
        &self,
        shape: QueryShape2D,
        origin: Vec2,
        angle: f32,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQuery2D,
    ) -> Option<PhysicsHit2D> {
        let membership = Self::query_membership_predicate(query);
        let filter = self.build_query_filter(query, &membership);
        let pipeline = self.core.query_pipeline(filter);
        let pose = pose_from_pos_angle(origin, angle);
        let options = ShapeCastOptions {
            max_time_of_impact: max_distance,
            ..Default::default()
        };
        let dir = acacia_physics_rapier::dim2::vec2_to_rapier(dir);
        let (handle, hit) = match shape {
            QueryShape2D::Circle { radius } => pipeline.cast_shape(&pose, dir, &Ball::new(radius), options)?,
            QueryShape2D::Box { half_extents } => {
                pipeline.cast_shape(
                    &pose,
                    dir,
                    &Cuboid::new(acacia_physics_rapier::dim2::vec2_to_rapier(half_extents)),
                    options,
                )?
            }
            QueryShape2D::Capsule { half_height, radius } => {
                pipeline.cast_shape(&pose, dir, &Capsule::new_y(half_height, radius), options)?
            }
        };
        let entity = self.core.collider_to_entity.get(&handle).copied()?;
        Some(PhysicsHit2D {
            entity,
            point: vec2_from_rapier(hit.witness1),
            normal: vec2_from_rapier(hit.normal1),
            distance: hit.time_of_impact,
        })
    }

    fn depenetration(
        &self,
        shape: QueryShape2D,
        origin: Vec2,
        angle: f32,
        skin_width: f32,
        query: PhysicsQuery2D,
    ) -> Vec2 {
        let membership = Self::query_membership_predicate(query);
        let filter = self.build_query_filter(query, &membership);
        let pose = pose_from_pos_angle(origin, angle);
        let shared: SharedShape = match shape {
            QueryShape2D::Circle { radius } => SharedShape::ball(radius),
            QueryShape2D::Box { half_extents } => SharedShape::cuboid(half_extents.x, half_extents.y),
            QueryShape2D::Capsule { half_height, radius } => SharedShape::capsule_y(half_height, radius),
        };
        self.core.depenetrate_bvh(&shared, &pose, origin, skin_width, filter)
    }

    fn overlap_circle(&self, center: Vec2, radius: f32, query: PhysicsQuery2D) -> Vec<OverlapHit2D> {
        let membership = Self::query_membership_predicate(query);
        let filter = self.build_query_filter(query, &membership);
        let pipeline = self.core.query_pipeline(filter);
        pipeline
            .intersect_shape(pose_from_pos_angle(center, 0.0), &Ball::new(radius))
            .filter_map(|(handle, _)| {
                self.core
                    .collider_to_entity
                    .get(&handle)
                    .copied()
                    .map(|entity| OverlapHit2D { entity })
            })
            .collect()
    }

    fn overlap_box(&self, center: Vec2, half_extents: Vec2, angle: f32, query: PhysicsQuery2D) -> Vec<OverlapHit2D> {
        let membership = Self::query_membership_predicate(query);
        let filter = self.build_query_filter(query, &membership);
        let pipeline = self.core.query_pipeline(filter);
        pipeline
            .intersect_shape(
                pose_from_pos_angle(center, angle),
                &Cuboid::new(acacia_physics_rapier::dim2::vec2_to_rapier(half_extents)),
            )
            .filter_map(|(handle, _)| {
                self.core
                    .collider_to_entity
                    .get(&handle)
                    .copied()
                    .map(|entity| OverlapHit2D { entity })
            })
            .collect()
    }

    fn point_inside(&self, point: Vec2, query: PhysicsQuery2D) -> Vec<OverlapHit2D> {
        let membership = Self::query_membership_predicate(query);
        let filter = self.build_query_filter(query, &membership);
        let pipeline = self.core.query_pipeline(filter);
        pipeline
            .intersect_point(acacia_physics_rapier::dim2::vec2_to_rapier(point))
            .filter_map(|(handle, _)| {
                self.core
                    .collider_to_entity
                    .get(&handle)
                    .copied()
                    .map(|entity| OverlapHit2D { entity })
            })
            .collect()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    };
}
