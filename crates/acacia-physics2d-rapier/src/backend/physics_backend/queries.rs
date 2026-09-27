macro_rules! physics_backend_queries {
    () => {
    fn raycast(
        &self,
        origin: Vec2,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQuery2D,
    ) -> Option<PhysicsHit2D> {
        let membership = Self::query_membership_predicate(query);
        let filter = self.build_query_filter(query, &membership);
        let pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        let ray = Ray::new(vec2_to_rapier(origin), vec2_to_rapier(dir));
        let (handle, intersection) = pipeline.cast_ray_and_get_normal(&ray, max_distance, true)?;
        let entity = *self.collider_to_entity.get(&handle)?;
        Some(PhysicsHit2D {
            entity,
            point: vec2_from_rapier(ray.point_at(intersection.time_of_impact)),
            normal: vec2_from_rapier(intersection.normal),
            distance: intersection.time_of_impact,
        })
    }

    fn raycast_all(
        &self,
        origin: Vec2,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQuery2D,
    ) -> Vec<PhysicsHit2D> {
        let membership = Self::query_membership_predicate(query);
        let filter = self.build_query_filter(query, &membership);
        let pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        let ray = Ray::new(vec2_to_rapier(origin), vec2_to_rapier(dir));
        let mut hits: Vec<PhysicsHit2D> = pipeline
            .intersect_ray(ray, max_distance, true)
            .filter_map(|(handle, _, intersection)| {
                let entity = self.collider_to_entity.get(&handle).copied()?;
                Some(PhysicsHit2D {
                    entity,
                    point: vec2_from_rapier(ray.point_at(intersection.time_of_impact)),
                    normal: vec2_from_rapier(intersection.normal),
                    distance: intersection.time_of_impact,
                })
            })
            .collect();
        hits.sort_by(|a, b| {
            a.distance
                .partial_cmp(&b.distance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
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
        let pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        let pose = pose_from_pos_angle(origin, angle);
        let options = ShapeCastOptions {
            max_time_of_impact: max_distance,
            ..Default::default()
        };
        let dir = vec2_to_rapier(dir);
        let (handle, hit) = match shape {
            QueryShape2D::Circle { radius } => {
                let s = Ball::new(radius);
                pipeline.cast_shape(&pose, dir, &s, options)?
            }
            QueryShape2D::Box { half_extents } => {
                let s = Cuboid::new(vec2_to_rapier(half_extents));
                pipeline.cast_shape(&pose, dir, &s, options)?
            }
            QueryShape2D::Capsule {
                half_height,
                radius,
            } => {
                let s = Capsule::new_y(half_height, radius);
                pipeline.cast_shape(&pose, dir, &s, options)?
            }
        };
        let entity = self.collider_to_entity.get(&handle).copied()?;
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
        use rapier2d::parry::query::contact;

        let membership = Self::query_membership_predicate(query);
        let filter = self.build_query_filter(query, &membership);
        let pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        let pose = pose_from_pos_angle(origin, angle);
        let shared: SharedShape = match shape {
            QueryShape2D::Circle { radius } => SharedShape::ball(radius),
            QueryShape2D::Box { half_extents } => {
                SharedShape::cuboid(half_extents.x, half_extents.y)
            }
            QueryShape2D::Capsule {
                half_height,
                radius,
            } => SharedShape::capsule_y(half_height, radius),
        };
        let shape_aabb = shared.compute_aabb(&pose);

        let mut push = Vec2::ZERO;
        let leaves = pipeline
            .bvh
            .leaves(|node: &rapier2d::parry::partitioning::BvhNode| {
                node.aabb().intersects(&shape_aabb)
            });
        for leaf in leaves {
            let Some((collider, handle)) = pipeline.colliders.get_unknown_gen(leaf) else {
                continue;
            };
            if !pipeline.filter.test(pipeline.bodies, handle, collider) {
                continue;
            }

            let Ok(Some(contact)) = contact(
                &pose,
                shared.as_ref(),
                collider.position(),
                collider.shape(),
                0.0,
            ) else {
                continue;
            };

            let penetration = -contact.dist;
            let mut separation = -vec2_from_rapier(contact.normal1);

            let (dir, push_dist) = if penetration > skin_width {
                let dir = separation.normalize_or_zero();
                (dir, penetration + skin_width)
            } else {
                let projection = collider.shape().project_point(
                    collider.position(),
                    vec2_to_rapier(origin),
                    false,
                );
                if !projection.is_inside {
                    continue;
                }
                let to_surface = vec2_from_rapier(projection.point) - origin;
                separation = to_surface;
                let dir = separation.normalize_or_zero();
                if dir == Vec2::ZERO {
                    continue;
                }
                let aabb = shared.compute_local_aabb();
                let half = aabb.half_extents();
                let extent = half.x * dir.x.abs() + half.y * dir.y.abs();
                (dir, to_surface.length() + extent + skin_width)
            };

            if dir == Vec2::ZERO {
                continue;
            }
            let correction = dir * push_dist;
            push = Vec2::new(
                max_toward(push.x, correction.x),
                max_toward(push.y, correction.y),
            );
        }
        push
    }

    fn overlap_circle(
        &self,
        center: Vec2,
        radius: f32,
        query: PhysicsQuery2D,
    ) -> Vec<OverlapHit2D> {
        let membership = Self::query_membership_predicate(query);
        let filter = self.build_query_filter(query, &membership);
        let pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        let pose = pose_from_pos_angle(center, 0.0);
        let s = Ball::new(radius);
        pipeline
            .intersect_shape(pose, &s)
            .filter_map(|(handle, _)| {
                let entity = self.collider_to_entity.get(&handle).copied()?;
                Some(OverlapHit2D { entity })
            })
            .collect()
    }

    fn overlap_box(
        &self,
        center: Vec2,
        half_extents: Vec2,
        angle: f32,
        query: PhysicsQuery2D,
    ) -> Vec<OverlapHit2D> {
        let membership = Self::query_membership_predicate(query);
        let filter = self.build_query_filter(query, &membership);
        let pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        let pose = pose_from_pos_angle(center, angle);
        let s = Cuboid::new(vec2_to_rapier(half_extents));
        pipeline
            .intersect_shape(pose, &s)
            .filter_map(|(handle, _)| {
                let entity = self.collider_to_entity.get(&handle).copied()?;
                Some(OverlapHit2D { entity })
            })
            .collect()
    }

    fn point_inside(&self, point: Vec2, query: PhysicsQuery2D) -> Vec<OverlapHit2D> {
        let membership = Self::query_membership_predicate(query);
        let filter = self.build_query_filter(query, &membership);
        let pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        pipeline
            .intersect_point(vec2_to_rapier(point))
            .filter_map(|(handle, _)| {
                let entity = self.collider_to_entity.get(&handle).copied()?;
                Some(OverlapHit2D { entity })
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
