#[macro_export]
macro_rules! define_rapier_queries_impl {
    (
        $rapier:ident,
        $vec_ty:ty,
        $to_vec:path,
        $from_vec:path,
        $combine_push:expr,
        $extent_along:expr
    ) => {
        impl RapierCore {
            /// Membership filter predicate matching `CollisionFilter::matches_query`.
            pub fn query_membership_predicate(mask: u32) -> impl Fn(ColliderHandle, &Collider) -> bool {
                move |_, collider| collider.collision_groups().memberships.bits() & mask != 0
            }

            pub fn build_query_filter<'a>(
                &self,
                membership: &'a impl Fn(ColliderHandle, &Collider) -> bool,
                ignore: Option<Entity>,
                exclude_sensors: bool,
                exclude_solids: bool,
            ) -> QueryFilter<'a> {
                let mut filter = QueryFilter::default().predicate(membership);
                if exclude_sensors {
                    filter = filter.exclude_sensors();
                }
                if exclude_solids {
                    filter = filter.exclude_solids();
                }
                if let Some(entity) = ignore {
                    if let Some(body) = self.lookup_body(entity) {
                        filter = filter.exclude_rigid_body(body);
                    }
                    if let Some(collider) = self.lookup_collider(entity) {
                        filter = filter.exclude_collider(collider);
                    }
                }
                filter
            }

            pub fn query_pipeline<'a>(&'a self, filter: QueryFilter<'a>) -> QueryPipeline<'a> {
                self.broad_phase.as_query_pipeline(
                    self.narrow_phase.query_dispatcher(),
                    &self.rigid_body_set,
                    &self.collider_set,
                    filter,
                )
            }

            /// Shared BVH AABB + GJK/EPA contact + `project_point` engulfed fallback
            /// depenetration solver across 2D and 3D Rapier worlds.
            pub fn depenetrate_bvh(
                &self,
                shared: &SharedShape,
                pose: &Pose,
                origin: $vec_ty,
                skin_width: f32,
                filter: QueryFilter<'_>,
            ) -> $vec_ty {
                use $rapier::parry::partitioning::BvhNode;
                use $rapier::parry::query::contact;

                let pipeline = self.query_pipeline(filter);
                let shape_aabb = shared.compute_aabb(pose);
                let origin_rapier = $to_vec(origin);
                let mut push = <$vec_ty>::ZERO;

                let leaves = pipeline
                    .bvh
                    .leaves(|node: &BvhNode| node.aabb().intersects(&shape_aabb));
                for leaf in leaves {
                    let Some((collider, handle)) = pipeline.colliders.get_unknown_gen(leaf) else {
                        continue;
                    };
                    if !pipeline.filter.test(pipeline.bodies, handle, collider) {
                        continue;
                    }
                    let Ok(Some(contact)) = contact(pose, shared.as_ref(), collider.position(), collider.shape(), 0.0)
                    else {
                        continue;
                    };

                    let penetration = -contact.dist;
                    let mut separation = -$from_vec(contact.normal1);
                    let (dir, push_dist) = if penetration > skin_width {
                        (separation.normalize_or_zero(), penetration + skin_width)
                    } else {
                        let projection = collider
                            .shape()
                            .project_point(collider.position(), origin_rapier, false);
                        if !projection.is_inside {
                            continue;
                        }
                        let to_surface = $from_vec(projection.point) - origin;
                        separation = to_surface;
                        let dir = separation.normalize_or_zero();
                        if dir == <$vec_ty>::ZERO {
                            continue;
                        }
                        let extent = $extent_along(shared, dir);
                        (dir, to_surface.length() + extent + skin_width)
                    };

                    if dir == <$vec_ty>::ZERO {
                        continue;
                    }
                    let correction = dir * push_dist;
                    push = $combine_push(push, correction);
                }
                push
            }
        }
    };
}
