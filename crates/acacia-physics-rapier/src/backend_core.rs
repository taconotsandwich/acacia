#[macro_export]
macro_rules! define_rapier_core_impl {
    (
        $rapier:ident,
        $vec_ty:ty,
        $to_vec:path,
        $from_vec:path,
        $tangent_ty:ty,
        $tangent_zero:expr,
        $extract_tangent:expr,
        $accumulate_tangent:expr,
        $swap_tangent:expr
    ) => {
        use acacia_core::{BodyType, CombineMode, Entity, PhysicsEventPhase};
        use acacia_physics_core::engine::contact_point;
        use acacia_physics_core::{Collider as EcsCollider, ContactPoint, PhysicsLiveEntities, PhysicsVector};
        use hashbrown::{HashMap, HashSet};
        use smallvec::SmallVec;
        use $rapier::dynamics::CoefficientCombineRule;
        use $rapier::geometry::NEW_CONTACT_BIT;
        use $rapier::parry::utils::PoseOpt;
        use $rapier::prelude::*;

        use $crate::common::{entity_from_u64, entity_to_u64, ordered_pair, pair_key};

        /// Map a [`CombineMode`] to Rapier's `CoefficientCombineRule`.
        pub fn combine_rule(mode: CombineMode) -> CoefficientCombineRule {
            match mode {
                CombineMode::Minimum => CoefficientCombineRule::Min,
                CombineMode::Maximum => CoefficientCombineRule::Max,
                CombineMode::Multiply => CoefficientCombineRule::Multiply,
                _ => CoefficientCombineRule::Average,
            }
        }

        /// Map Acacia [`BodyType`] to Rapier [`RigidBodyType`].
        pub fn body_type_to_rapier(bt: BodyType) -> RigidBodyType {
            match bt {
                BodyType::Dynamic => RigidBodyType::Dynamic,
                BodyType::Kinematic => RigidBodyType::KinematicPositionBased,
                _ => RigidBodyType::Fixed,
            }
        }

        /// Build Rapier [`InteractionGroups`] using `InteractionTestMode::And`
        /// matching [`acacia_ecs::CollisionFilter::allows`].
        pub fn interaction_groups<V: PhysicsVector, S>(collider: Option<&EcsCollider<V, S>>) -> InteractionGroups {
            let filter = collider.map(EcsCollider::filter).unwrap_or_default();
            InteractionGroups::new(
                Group::from_bits_retain(filter.membership.value()),
                Group::from_bits_retain(filter.mask.value()),
                InteractionTestMode::And,
            )
        }

        /// Core Rapier world state and bidirectional ECS-to-handle maps.
        pub struct RapierCore {
            pub pipeline: PhysicsPipeline,
            pub rigid_body_set: RigidBodySet,
            pub collider_set: ColliderSet,
            pub impulse_joint_set: ImpulseJointSet,
            pub multibody_joint_set: MultibodyJointSet,
            pub soft_body_set: SoftBodySet,
            pub island_manager: IslandManager,
            pub broad_phase: BroadPhaseBvh,
            pub narrow_phase: NarrowPhase,
            pub ccd_solver: CCDSolver,
            pub integration_parameters: IntegrationParameters,

            pub entity_to_body: HashMap<Entity, RigidBodyHandle>,
            pub body_to_entity: HashMap<RigidBodyHandle, Entity>,
            pub entity_to_collider: HashMap<Entity, ColliderHandle>,
            pub collider_to_entity: HashMap<ColliderHandle, Entity>,
            pub entity_to_joint: HashMap<Entity, ImpulseJointHandle>,

            pub active_collisions: HashSet<[u64; 2]>,
            pub active_triggers: HashSet<[u64; 2]>,
            /// Linear velocity of every moving body as the last step began, so a
            /// collision reports how fast its bodies met rather than the velocity
            /// the solver left them with.
            step_start_velocities: HashMap<RigidBodyHandle, $vec_ty>,
            event_collision_pairs_scratch: HashSet<[u64; 2]>,
            event_trigger_pairs_scratch: HashSet<[u64; 2]>,
            cleanup_tracked_entities: Vec<Entity>,
            /// The bodies that hold a force or torque after a step, kept so the
            /// list holds its capacity.
            forced_bodies: Vec<RigidBodyHandle>,
        }

        impl Default for RapierCore {
            fn default() -> Self {
                Self::new()
            }
        }

        impl RapierCore {
            pub fn new() -> Self {
                Self {
                    pipeline: PhysicsPipeline::new(),
                    rigid_body_set: RigidBodySet::new(),
                    collider_set: ColliderSet::new(),
                    impulse_joint_set: ImpulseJointSet::new(),
                    multibody_joint_set: MultibodyJointSet::new(),
                    soft_body_set: SoftBodySet::new(),
                    island_manager: IslandManager::new(),
                    broad_phase: BroadPhaseBvh::new(),
                    narrow_phase: NarrowPhase::new(),
                    ccd_solver: CCDSolver::new(),
                    integration_parameters: IntegrationParameters::default(),
                    entity_to_body: HashMap::new(),
                    body_to_entity: HashMap::new(),
                    entity_to_collider: HashMap::new(),
                    collider_to_entity: HashMap::new(),
                    entity_to_joint: HashMap::new(),
                    active_collisions: HashSet::new(),
                    active_triggers: HashSet::new(),
                    step_start_velocities: HashMap::new(),
                    event_collision_pairs_scratch: HashSet::new(),
                    event_trigger_pairs_scratch: HashSet::new(),
                    cleanup_tracked_entities: Vec::new(),
                    forced_bodies: Vec::new(),
                }
            }

            pub fn insert_body(&mut self, entity: Entity, body: RigidBody) -> RigidBodyHandle {
                let handle = self.rigid_body_set.insert(body);
                self.entity_to_body.insert(entity, handle);
                self.body_to_entity.insert(handle, entity);
                handle
            }

            pub fn insert_collider(
                &mut self,
                entity: Entity,
                collider: Collider,
                parent: RigidBodyHandle,
            ) -> ColliderHandle {
                let handle = self
                    .collider_set
                    .insert_with_parent(collider, parent, &mut self.rigid_body_set);
                self.entity_to_collider.insert(entity, handle);
                self.collider_to_entity.insert(handle, entity);
                handle
            }

            pub fn insert_collider_standalone(&mut self, entity: Entity, collider: Collider) -> ColliderHandle {
                let handle = self.collider_set.insert(collider);
                self.entity_to_collider.insert(entity, handle);
                self.collider_to_entity.insert(handle, entity);
                handle
            }

            pub fn attach_child_collider(
                &mut self,
                child_entity: Entity,
                parent_entity: Entity,
                collider: Collider,
            ) -> Option<ColliderHandle> {
                let body_handle = self.entity_to_body.get(&parent_entity).copied()?;
                Some(self.insert_collider(child_entity, collider, body_handle))
            }

            pub fn insert_joint(
                &mut self,
                entity: Entity,
                body_a: RigidBodyHandle,
                body_b: RigidBodyHandle,
                joint: impl Into<GenericJoint>,
            ) -> ImpulseJointHandle {
                let handle = self.impulse_joint_set.insert(body_a, body_b, joint, true);
                self.entity_to_joint.insert(entity, handle);
                handle
            }

            pub fn lookup_entity_by_body(&self, handle: RigidBodyHandle) -> Option<Entity> {
                self.body_to_entity.get(&handle).copied()
            }

            pub fn lookup_entity_by_collider(&self, handle: ColliderHandle) -> Option<Entity> {
                self.collider_to_entity.get(&handle).copied()
            }

            pub fn lookup_body(&self, entity: Entity) -> Option<RigidBodyHandle> {
                self.entity_to_body.get(&entity).copied()
            }

            pub fn lookup_collider(&self, entity: Entity) -> Option<ColliderHandle> {
                self.entity_to_collider.get(&entity).copied()
            }

            pub fn lookup_joint(&self, entity: Entity) -> Option<ImpulseJointHandle> {
                self.entity_to_joint.get(&entity).copied()
            }

            pub fn body(&self, entity: Entity) -> Option<&RigidBody> {
                let handle = self.lookup_body(entity)?;
                self.rigid_body_set.get(handle)
            }

            pub fn body_mut(&mut self, entity: Entity) -> Option<&mut RigidBody> {
                let handle = self.lookup_body(entity)?;
                self.rigid_body_set.get_mut(handle)
            }

            pub fn collider(&self, entity: Entity) -> Option<&Collider> {
                let handle = self.lookup_collider(entity)?;
                self.collider_set.get(handle)
            }

            pub fn has_body(&self, entity: Entity) -> bool {
                self.entity_to_body.contains_key(&entity)
            }

            pub fn has_collider(&self, entity: Entity) -> bool {
                self.entity_to_collider.contains_key(&entity)
            }

            pub fn has_joint(&self, entity: Entity) -> bool {
                self.entity_to_joint.contains_key(&entity)
            }

            pub fn body_count(&self) -> usize {
                self.entity_to_body.len()
            }

            pub fn sleeping_body_count(&self) -> usize {
                self.entity_to_body
                    .values()
                    .filter(|&&handle| {
                        self.rigid_body_set
                            .get(handle)
                            .is_some_and(RigidBody::is_sleeping)
                    })
                    .count()
            }

            pub fn collider_count(&self) -> usize {
                self.entity_to_collider.len()
            }

            pub fn joint_count(&self) -> usize {
                self.entity_to_joint.len()
            }

            pub fn tracked_entities(&self) -> Vec<Entity> {
                self.entity_to_body.keys().copied().collect()
            }

            pub fn tracked_child_collider_entities(&self) -> Vec<Entity> {
                self.entity_to_collider
                    .keys()
                    .copied()
                    .filter(|e| !self.entity_to_body.contains_key(e))
                    .collect()
            }

            pub fn wake_up(&mut self, entity: Entity) {
                if let Some(body) = self.body_mut(entity) {
                    body.wake_up(true);
                }
            }

            pub fn sleep(&mut self, entity: Entity) {
                if let Some(body) = self.body_mut(entity) {
                    body.sleep();
                }
            }

            pub fn is_sleeping(&self, entity: Entity) -> Option<bool> {
                self.body(entity).map(|b| b.is_sleeping())
            }

            pub fn mass(&self, entity: Entity) -> Option<f32> {
                self.body(entity).map(|b| b.mass())
            }

            pub fn center_of_mass(&self, entity: Entity) -> Option<$vec_ty> {
                self.body(entity).map(|b| $from_vec(b.center_of_mass()))
            }

            pub fn scratch_buffers_empty(&self) -> bool {
                self.cleanup_tracked_entities.is_empty()
                    && self.event_collision_pairs_scratch.is_empty()
                    && self.event_trigger_pairs_scratch.is_empty()
            }

            #[doc(hidden)]
            pub fn scratch_capacities(&self) -> (usize, usize, usize) {
                (
                    self.cleanup_tracked_entities.capacity(),
                    self.event_collision_pairs_scratch.capacity(),
                    self.event_trigger_pairs_scratch.capacity(),
                )
            }

            pub fn remove_collider(&mut self, entity: Entity) {
                if let Some(ch) = self.entity_to_collider.remove(&entity) {
                    self.collider_set.remove(
                        ch,
                        &mut self.island_manager,
                        &mut self.rigid_body_set,
                        &mut self.soft_body_set,
                        true,
                    );
                    self.collider_to_entity.remove(&ch);
                }
            }

            pub fn remove_joint(&mut self, entity: Entity) {
                if let Some(handle) = self.entity_to_joint.remove(&entity) {
                    self.impulse_joint_set.remove(handle, true);
                }
            }

            /// Remove a body and all attached colliders, invoking exit callbacks
            /// for any active collision or trigger pairs involving `entity`.
            pub fn remove_body(
                &mut self,
                entity: Entity,
                remove_collider_fallback: bool,
                mut on_collision_exit: impl FnMut(Entity, Entity),
                mut on_trigger_exit: impl FnMut(Entity, Entity),
            ) {
                if let Some(body_handle) = self.entity_to_body.remove(&entity) {
                    let colliders_to_remove: Vec<ColliderHandle> = self
                        .rigid_body_set
                        .get(body_handle)
                        .map(|b| b.colliders().to_vec())
                        .unwrap_or_default();
                    for ch in colliders_to_remove {
                        if let Some(ce) = self.collider_to_entity.remove(&ch) {
                            self.entity_to_collider.remove(&ce);
                        }
                    }
                    // Removing the body takes its joints out of the simulation.
                    // Their entities give up the handles with them, so a joint
                    // is built again once its bodies are.
                    let attached_joints: Vec<ImpulseJointHandle> = self
                        .impulse_joint_set
                        .attached_joints(body_handle)
                        .map(|(_, _, joint, _)| joint)
                        .collect();
                    if !attached_joints.is_empty() {
                        self.entity_to_joint
                            .retain(|_, joint| !attached_joints.contains(joint));
                    }
                    self.rigid_body_set.remove(
                        body_handle,
                        &mut self.island_manager,
                        &mut self.collider_set,
                        &mut self.impulse_joint_set,
                        &mut self.multibody_joint_set,
                        &mut self.soft_body_set,
                        true,
                    );
                    self.body_to_entity.remove(&body_handle);

                    let entity_bits = entity_to_u64(entity);
                    self.active_collisions.retain(|key| {
                        if key[0] == entity_bits || key[1] == entity_bits {
                            on_collision_exit(entity_from_u64(key[0]), entity_from_u64(key[1]));
                            false
                        } else {
                            true
                        }
                    });
                    self.active_triggers.retain(|key| {
                        if key[0] == entity_bits || key[1] == entity_bits {
                            on_trigger_exit(entity_from_u64(key[0]), entity_from_u64(key[1]));
                            false
                        } else {
                            true
                        }
                    });
                } else if remove_collider_fallback {
                    self.remove_collider(entity);
                }
            }

            /// Remove the bodies and colliders of entities missing from
            /// `live.bodies` and the joints of entities missing from
            /// `live.joints`. An entity that was despawned, or lost its joint
            /// component, has no row to report it by, so this sweep is what
            /// takes its joint out.
            pub fn cleanup_dead_live(
                &mut self,
                live: &PhysicsLiveEntities,
                mut on_collision_exit: impl FnMut(Entity, Entity),
                mut on_trigger_exit: impl FnMut(Entity, Entity),
            ) {
                self.cleanup_tracked_entities.clear();
                self.cleanup_tracked_entities
                    .extend(self.entity_to_body.keys().copied());
                while let Some(e) = self.cleanup_tracked_entities.pop() {
                    if !live.bodies.contains(&e) {
                        self.remove_body(e, true, &mut on_collision_exit, &mut on_trigger_exit);
                    }
                }
                self.cleanup_tracked_entities.clear();
                self.cleanup_tracked_entities
                    .extend(self.entity_to_collider.keys().copied());
                while let Some(e) = self.cleanup_tracked_entities.pop() {
                    if !live.bodies.contains(&e) {
                        self.remove_collider(e);
                    }
                }
                self.cleanup_tracked_entities.clear();
                self.cleanup_tracked_entities
                    .extend(self.entity_to_joint.keys().copied());
                while let Some(e) = self.cleanup_tracked_entities.pop() {
                    if !live.joints.contains(&e) {
                        self.remove_joint(e);
                    }
                }
            }

            /// Step the simulation once under `gravity`. The forces and torques
            /// the bodies took into the step are gone after it.
            pub fn step_pipeline(&mut self, gravity: Vector) {
                self.step_start_velocities.clear();
                for (handle, body) in self.rigid_body_set.iter() {
                    if !body.is_fixed() && !body.is_sleeping() {
                        self.step_start_velocities
                            .insert(handle, $from_vec(body.linvel()));
                    }
                }
                self.pipeline.step(
                    gravity,
                    &self.integration_parameters,
                    &mut self.island_manager,
                    &mut self.broad_phase,
                    &mut self.narrow_phase,
                    &mut self.rigid_body_set,
                    &mut self.collider_set,
                    &mut self.impulse_joint_set,
                    &mut self.multibody_joint_set,
                    &mut self.soft_body_set,
                    &mut self.ccd_solver,
                    &(),
                    &(),
                );
                self.reset_applied_forces();
            }

            /// Clear the forces and torques the bodies took into the last step,
            /// so each acts for one step. Only a body that holds one is borrowed
            /// mutably: Rapier takes a mutably borrowed body as changed by the
            /// user and goes over it again in its next step.
            fn reset_applied_forces(&mut self) {
                let bodies = &mut self.rigid_body_set;
                self.forced_bodies.extend(
                    bodies
                        .iter()
                        .filter(|(_, body)| {
                            body.user_force() != Vector::default() || body.user_torque() != AngVector::default()
                        })
                        .map(|(handle, _)| handle),
                );
                for handle in self.forced_bodies.drain(..) {
                    if let Some(body) = bodies.get_mut(handle) {
                        body.reset_forces(false);
                        body.reset_torques(false);
                    }
                }
            }

            /// Linear velocity the body of `collider` had as the last step
            /// began. Zero for a collider without a body, or one whose body was
            /// fixed or asleep.
            fn step_start_velocity(&self, collider: &Collider) -> $vec_ty {
                collider
                    .parent()
                    .and_then(|body| self.step_start_velocities.get(&body))
                    .copied()
                    .unwrap_or_default()
            }

            /// [`Self::step_start_velocity`] of the collider `entity` owns.
            fn entity_step_start_velocity(&self, entity: Entity) -> $vec_ty {
                self.entity_to_collider
                    .get(&entity)
                    .and_then(|handle| self.collider_set.get(*handle))
                    .map(|collider| self.step_start_velocity(collider))
                    .unwrap_or_default()
            }

            /// Whether `collider` cannot have moved in the last step: it has no
            /// body, or its body is fixed or asleep.
            fn collider_is_at_rest(&self, collider: &Collider) -> bool {
                collider
                    .parent()
                    .and_then(|body| self.rigid_body_set.get(body))
                    .is_none_or(|body| body.is_fixed() || body.is_sleeping())
            }

            /// Walk NarrowPhase contact/intersection pairs and diff against
            /// `active_collisions`/`active_triggers` to synthesize Enter/Stay/Exit.
            /// A continuing pair whose colliders are both at rest stays in its
            /// active set and sends no Stay.
            /// A collision's relative velocity is the second entity's body
            /// velocity minus the first's, both as the step began. Its contact
            /// normals point from the first entity to the second.
            pub fn collect_events<C, T>(
                &mut self,
                canonicalize_pair: bool,
                out_collisions: &mut Vec<C>,
                out_triggers: &mut Vec<T>,
                mut make_collision: impl FnMut(
                    Entity,
                    Entity,
                    PhysicsEventPhase,
                    SmallVec<[ContactPoint<$vec_ty>; 4]>,
                    f32,
                    $tangent_ty,
                    $vec_ty,
                ) -> C,
                mut make_trigger: impl FnMut(Entity, Entity, PhysicsEventPhase) -> T,
            ) {
                self.event_collision_pairs_scratch.clear();
                self.event_trigger_pairs_scratch.clear();

                for pair in self.narrow_phase.contact_pairs() {
                    let Some(&entity_a) = self.collider_to_entity.get(&pair.collider1) else {
                        continue;
                    };
                    let Some(&entity_b) = self.collider_to_entity.get(&pair.collider2) else {
                        continue;
                    };
                    if !pair.has_any_active_contact() {
                        continue;
                    }
                    let (Some(collider_a), Some(collider_b)) = (
                        self.collider_set.get(pair.collider1),
                        self.collider_set.get(pair.collider2),
                    ) else {
                        continue;
                    };

                    let key = pair_key(entity_a, entity_b);
                    self.event_collision_pairs_scratch.insert(key);
                    let kind = if self.active_collisions.contains(&key) {
                        if self.collider_is_at_rest(collider_a) && self.collider_is_at_rest(collider_b) {
                            continue;
                        }
                        PhysicsEventPhase::Stay
                    } else {
                        PhysicsEventPhase::Enter
                    };

                    let (ea, eb) = if canonicalize_pair {
                        ordered_pair(entity_a, entity_b)
                    } else {
                        (entity_a, entity_b)
                    };
                    let swapped = ea != entity_a;

                    let mut contact_points: SmallVec<[ContactPoint<$vec_ty>; 4]> = SmallVec::new();
                    let mut total_normal_impulse = 0.0_f32;
                    let mut total_tangent_impulse = $tangent_zero;

                    for manifold in pair.solver_manifolds() {
                        let normal = $from_vec(manifold.data.normal);
                        let normal = if swapped { -normal } else { normal };
                        let pose_a = manifold.subshape_pos1().prepend_to(collider_a.position());
                        let pose_b = manifold.subshape_pos2().prepend_to(collider_b.position());
                        for sc in &manifold.data.solver_contacts {
                            let id = sc.contact_id[0] & !NEW_CONTACT_BIT;
                            let Some(point) = manifold.points.get(id as usize) else {
                                continue;
                            };
                            let position = (pose_a * point.local_p1).midpoint(pose_b * point.local_p2);
                            contact_points.push(contact_point(
                                $from_vec(position),
                                normal,
                                -sc.dist,
                                point.data.warmstart_impulse,
                            ));
                            total_normal_impulse += point.data.warmstart_impulse;
                            $accumulate_tangent(&mut total_tangent_impulse, $extract_tangent(point));
                        }
                    }

                    if swapped {
                        total_tangent_impulse = $swap_tangent(total_tangent_impulse);
                    }
                    let velocity_a = self.step_start_velocity(collider_a);
                    let velocity_b = self.step_start_velocity(collider_b);
                    let relative_velocity = if swapped {
                        velocity_a - velocity_b
                    } else {
                        velocity_b - velocity_a
                    };
                    out_collisions.push(make_collision(
                        ea,
                        eb,
                        kind,
                        contact_points,
                        total_normal_impulse,
                        total_tangent_impulse,
                        relative_velocity,
                    ));
                }

                for &key in &self.active_collisions {
                    if !self.event_collision_pairs_scratch.contains(&key) {
                        let entity_a = entity_from_u64(key[0]);
                        let entity_b = entity_from_u64(key[1]);
                        out_collisions.push(make_collision(
                            entity_a,
                            entity_b,
                            PhysicsEventPhase::Exit,
                            SmallVec::new(),
                            0.0,
                            $tangent_zero,
                            self.entity_step_start_velocity(entity_b) - self.entity_step_start_velocity(entity_a),
                        ));
                    }
                }

                for (h1, h2, intersecting) in self.narrow_phase.intersection_pairs() {
                    if !intersecting {
                        continue;
                    }
                    let Some(&entity_a) = self.collider_to_entity.get(&h1) else {
                        continue;
                    };
                    let Some(&entity_b) = self.collider_to_entity.get(&h2) else {
                        continue;
                    };
                    let key = pair_key(entity_a, entity_b);
                    self.event_trigger_pairs_scratch.insert(key);
                    let kind = if self.active_triggers.contains(&key) {
                        let at_rest = |handle| {
                            self.collider_set
                                .get(handle)
                                .is_none_or(|collider| self.collider_is_at_rest(collider))
                        };
                        if at_rest(h1) && at_rest(h2) {
                            continue;
                        }
                        PhysicsEventPhase::Stay
                    } else {
                        PhysicsEventPhase::Enter
                    };
                    let (ea, eb) = if canonicalize_pair {
                        ordered_pair(entity_a, entity_b)
                    } else {
                        (entity_a, entity_b)
                    };
                    out_triggers.push(make_trigger(ea, eb, kind));
                }

                for &key in &self.active_triggers {
                    if !self.event_trigger_pairs_scratch.contains(&key) {
                        out_triggers.push(make_trigger(
                            entity_from_u64(key[0]),
                            entity_from_u64(key[1]),
                            PhysicsEventPhase::Exit,
                        ));
                    }
                }

                self.active_collisions.clear();
                self.active_collisions
                    .extend(self.event_collision_pairs_scratch.iter().copied());
                self.active_triggers.clear();
                self.active_triggers
                    .extend(self.event_trigger_pairs_scratch.iter().copied());
                self.event_collision_pairs_scratch.clear();
                self.event_trigger_pairs_scratch.clear();
            }
        }
    };
}
