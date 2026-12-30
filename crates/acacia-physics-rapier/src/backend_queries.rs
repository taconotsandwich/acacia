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
                use $rapier::parry::query::{
                    ContactManifold, DefaultQueryDispatcher, PersistentQueryDispatcher, contact,
                };

                // Ignore floating-point noise on flush contacts while resolving
                // shallow overlaps `0 < p <= skin_width` so subsequent shape casts
                // do not stall at zero distance.
                const PENETRATION_EPSILON: f32 = 1.0e-5;

                let pipeline = self.query_pipeline(filter);
                let shape_aabb = shared.compute_aabb(pose);
                let origin_rapier = $to_vec(origin);
                let mut push = <$vec_ty>::ZERO;
                let mut manifolds: Vec<ContactManifold<(), ()>> = Vec::new();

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

                    let mut penetration = -contact.dist;
                    let mut separation = -$from_vec(contact.normal1);
                    if penetration <= PENETRATION_EPSILON {
                        // GJK with `exact_dist = true` can stop on a curved-shape chord
                        // when a shallow overlap falls within `eps_rel * support_scale`,
                        // reporting `dist >= 0`. The contact manifold strips border radii
                        // for capsules and uses exact SAT for cuboids, recovering the true
                        // depth and normal.
                        manifolds.clear();
                        let pos12 = pose.inv_mul(collider.position());
                        let mut workspace = None;
                        if DefaultQueryDispatcher
                            .contact_manifolds(
                                &pos12,
                                shared.as_ref(),
                                collider.shape(),
                                0.0,
                                &mut manifolds,
                                &mut workspace,
                            )
                            .is_ok()
                        {
                            for manifold in &manifolds {
                                if let Some(deepest) = manifold.find_deepest_contact() {
                                    let manifold_pen = -deepest.dist;
                                    if manifold_pen > penetration {
                                        let local_n1 = manifold
                                            .subshape_pos1()
                                            .map_or(manifold.local_n1, |sub| sub.rotation * manifold.local_n1);
                                        penetration = manifold_pen;
                                        separation = -$from_vec(pose.rotation * local_n1);
                                    }
                                }
                            }
                        }
                    }

                    let (dir, push_dist) = if penetration > PENETRATION_EPSILON {
                        (separation.normalize_or_zero(), penetration + skin_width)
                    } else {
                        let projection = collider
                            .shape()
                            .project_point(collider.position(), origin_rapier, false);
                        if !projection.is_inside {
                            continue;
                        }
                        let to_surface = $from_vec(projection.point) - origin;
                        let dir = to_surface.normalize_or_zero();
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
