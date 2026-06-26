use acacia_core::Entity;
use acacia_ecs::Resource;
use glam::{Quat, Vec3};
use hashbrown::{HashMap, HashSet};
use smallvec::SmallVec;

use rapier3d::prelude::*;

use crate::conversions::{isometry_to_rapier, vec3_from_rapier};
use crate::events::{
    CollisionEvent, CollisionEventKind, ContactPoint, JointBrokenEvent, TriggerEvent,
    TriggerEventKind,
};
use crate::queries::{OverlapHit, PhysicsHit, PhysicsQueryFilter, QueryShape, QueryTriggerMode};

/// Encode an `Entity` as a raw `u64` for use in hash-set keys.
#[inline]
fn entity_to_u64(e: Entity) -> u64 {
    (e.generation() as u64) << 32 | e.index() as u64
}

/// Decode a raw `u64` back into an `Entity`.
#[inline]
fn entity_from_u64(v: u64) -> Entity {
    Entity::new(v as u32, (v >> 32) as u32)
}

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

/// The core physics simulation resource wrapping Rapier.
pub struct PhysicsWorld {
    pub(crate) pipeline: PhysicsPipeline,
    pub(crate) rigid_body_set: RigidBodySet,
    pub(crate) collider_set: ColliderSet,
    pub(crate) impulse_joint_set: ImpulseJointSet,
    pub(crate) multibody_joint_set: MultibodyJointSet,
    pub(crate) island_manager: IslandManager,
    pub(crate) broad_phase: DefaultBroadPhase,
    pub(crate) narrow_phase: NarrowPhase,
    pub(crate) ccd_solver: CCDSolver,
    pub(crate) integration_parameters: IntegrationParameters,

    entity_to_body: HashMap<Entity, RigidBodyHandle>,
    body_to_entity: HashMap<RigidBodyHandle, Entity>,
    entity_to_collider: HashMap<Entity, ColliderHandle>,
    pub(crate) collider_to_entity: HashMap<ColliderHandle, Entity>,
    entity_to_joint: HashMap<Entity, ImpulseJointHandle>,

    /// Currently active contact pairs (normalized so smaller entity index comes first).
    active_collisions: HashSet<[u64; 2]>,
    /// Currently active trigger overlaps (normalized).
    active_triggers: HashSet<[u64; 2]>,
    event_collision_pairs_scratch: HashSet<[u64; 2]>,
    event_trigger_pairs_scratch: HashSet<[u64; 2]>,
    cleanup_live_entities: HashSet<Entity>,
    cleanup_tracked_entities: HashSet<Entity>,
    /// Pending collision events, drained by the caller after each step.
    pub pending_collision_events: Vec<CollisionEvent>,
    /// Pending trigger events, drained by the caller after each step.
    pub pending_trigger_events: Vec<TriggerEvent>,
    /// Pending joint broken events, drained by the caller after each step.
    pub pending_joint_broken_events: Vec<JointBrokenEvent>,
}

impl PhysicsWorld {
    pub fn new() -> Self {
        Self {
            pipeline: PhysicsPipeline::new(),
            rigid_body_set: RigidBodySet::new(),
            collider_set: ColliderSet::new(),
            impulse_joint_set: ImpulseJointSet::new(),
            multibody_joint_set: MultibodyJointSet::new(),
            island_manager: IslandManager::new(),
            broad_phase: DefaultBroadPhase::new(),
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
            event_collision_pairs_scratch: HashSet::new(),
            event_trigger_pairs_scratch: HashSet::new(),
            cleanup_live_entities: HashSet::new(),
            cleanup_tracked_entities: HashSet::new(),
            pending_collision_events: Vec::new(),
            pending_trigger_events: Vec::new(),
            pending_joint_broken_events: Vec::new(),
        }
    }

    /// Insert a rigid body and map it to an ECS entity.
    /// Returns the Rapier handle.
    pub fn insert_body(&mut self, entity: Entity, body: RigidBody) -> RigidBodyHandle {
        let handle = self.rigid_body_set.insert(body);
        self.entity_to_body.insert(entity, handle);
        self.body_to_entity.insert(handle, entity);
        handle
    }

    /// Insert a collider attached to a rigid body and map it to an ECS entity.
    pub fn insert_collider(
        &mut self,
        entity: Entity,
        collider: Collider,
        parent: RigidBodyHandle,
    ) -> ColliderHandle {
        let handle =
            self.collider_set
                .insert_with_parent(collider, parent, &mut self.rigid_body_set);
        self.entity_to_collider.insert(entity, handle);
        self.collider_to_entity.insert(handle, entity);
        handle
    }

    /// Insert a collider without a parent body (static geometry).
    pub fn insert_collider_standalone(
        &mut self,
        entity: Entity,
        collider: Collider,
    ) -> ColliderHandle {
        let handle = self.collider_set.insert(collider);
        self.entity_to_collider.insert(entity, handle);
        self.collider_to_entity.insert(handle, entity);
        handle
    }

    /// Remove a rigid body and all its attached colliders.
    ///
    /// Also drains any active collision/trigger pairs involving this entity,
    /// emitting Exit events for each drained pair so that listeners observe
    /// a clean lifecycle even when bodies are removed mid-simulation.
    pub fn remove_body(&mut self, entity: Entity) {
        if let Some(body_handle) = self.entity_to_body.remove(&entity) {
            let colliders_to_remove: Vec<ColliderHandle> = self
                .rigid_body_set
                .get(body_handle)
                .map(|body| body.colliders().to_vec())
                .unwrap_or_default();

            for collider_handle in colliders_to_remove {
                if let Some(collider_entity) = self.collider_to_entity.remove(&collider_handle) {
                    self.entity_to_collider.remove(&collider_entity);
                }
            }

            self.rigid_body_set.remove(
                body_handle,
                &mut self.island_manager,
                &mut self.collider_set,
                &mut self.impulse_joint_set,
                &mut self.multibody_joint_set,
                true,
            );
            self.body_to_entity.remove(&body_handle);

            let entity_bits = entity_to_u64(entity);
            self.active_collisions.retain(|key| {
                if key[0] == entity_bits || key[1] == entity_bits {
                    let ea = entity_from_u64(key[0]);
                    let eb = entity_from_u64(key[1]);
                    self.pending_collision_events.push(CollisionEvent {
                        entity_a: ea,
                        entity_b: eb,
                        kind: CollisionEventKind::Exit,
                        contact_points: SmallVec::new(),
                        total_normal_impulse: 0.0,
                        total_tangent_impulse: Vec3::ZERO,
                    });
                    false
                } else {
                    true
                }
            });

            self.active_triggers.retain(|key| {
                if key[0] == entity_bits || key[1] == entity_bits {
                    let ea = entity_from_u64(key[0]);
                    let eb = entity_from_u64(key[1]);
                    self.pending_trigger_events.push(TriggerEvent {
                        entity_a: ea,
                        entity_b: eb,
                        kind: TriggerEventKind::Exit,
                    });
                    false
                } else {
                    true
                }
            });
        }
    }

    /// Remove a collider (but not its parent body).
    pub fn remove_collider(&mut self, entity: Entity) {
        if let Some(collider_handle) = self.entity_to_collider.remove(&entity) {
            self.collider_set.remove(
                collider_handle,
                &mut self.island_manager,
                &mut self.rigid_body_set,
                true,
            );
            self.collider_to_entity.remove(&collider_handle);
        }
    }

    /// Look up the ECS entity for a Rapier rigid body handle.
    pub fn lookup_entity_by_body(&self, handle: RigidBodyHandle) -> Option<Entity> {
        self.body_to_entity.get(&handle).copied()
    }

    /// Look up the ECS entity for a Rapier collider handle.
    pub fn lookup_entity_by_collider(&self, handle: ColliderHandle) -> Option<Entity> {
        self.collider_to_entity.get(&handle).copied()
    }

    /// Look up the Rapier rigid body handle for an ECS entity.
    pub fn lookup_body(&self, entity: Entity) -> Option<RigidBodyHandle> {
        self.entity_to_body.get(&entity).copied()
    }

    /// Look up the Rapier collider handle for an ECS entity.
    pub fn lookup_collider(&self, entity: Entity) -> Option<ColliderHandle> {
        self.entity_to_collider.get(&entity).copied()
    }

    /// Get a reference to a Rapier rigid body by entity.
    pub fn get_body(&self, entity: Entity) -> Option<&RigidBody> {
        self.entity_to_body
            .get(&entity)
            .and_then(|h| self.rigid_body_set.get(*h))
    }

    /// Get a mutable reference to a Rapier rigid body by entity.
    pub fn get_body_mut(&mut self, entity: Entity) -> Option<&mut RigidBody> {
        self.entity_to_body
            .get(&entity)
            .copied()
            .and_then(|h| self.rigid_body_set.get_mut(h))
    }

    /// Return a snapshot of all entities currently tracked (i.e. that have a
    /// Rapier rigid body).
    pub fn tracked_entities(&self) -> Vec<Entity> {
        self.entity_to_body.keys().copied().collect()
    }

    pub(crate) fn cleanup_dead_with_alive(
        &mut self,
        alive_entities: impl IntoIterator<Item = Entity>,
    ) {
        self.cleanup_live_entities.clear();
        self.cleanup_live_entities.extend(alive_entities);

        self.cleanup_tracked_entities.clear();
        self.cleanup_tracked_entities
            .extend(self.entity_to_body.keys().copied());

        while let Some(entity) = self.cleanup_tracked_entities.iter().next().copied() {
            self.cleanup_tracked_entities.remove(&entity);
            if !self.cleanup_live_entities.contains(&entity) {
                self.remove_body(entity);
            }
        }

        self.cleanup_live_entities.clear();
    }

    /// Number of tracked rigid bodies.
    pub fn body_count(&self) -> usize {
        self.entity_to_body.len()
    }

    /// Number of tracked colliders.
    pub fn collider_count(&self) -> usize {
        self.entity_to_collider.len()
    }

    /// Get the linear velocity of a rigid body.
    pub fn get_velocity(&self, entity: Entity) -> Option<Vec3> {
        self.get_body(entity).map(|b| b.linvel())
    }

    /// Get the angular velocity of a rigid body.
    pub fn get_angular_velocity(&self, entity: Entity) -> Option<Vec3> {
        self.get_body(entity).map(|b| b.angvel())
    }

    /// Set the linear velocity of a rigid body.
    pub fn set_velocity(&mut self, entity: Entity, velocity: Vec3) {
        if let Some(body) = self.get_body_mut(entity) {
            body.set_linvel(velocity, true);
        }
    }

    /// Set the angular velocity of a rigid body.
    pub fn set_angular_velocity(&mut self, entity: Entity, angular_velocity: Vec3) {
        if let Some(body) = self.get_body_mut(entity) {
            body.set_angvel(angular_velocity, true);
        }
    }

    /// Get the mass of a rigid body.
    pub fn get_mass(&self, entity: Entity) -> Option<f32> {
        self.get_body(entity).map(|b| b.mass())
    }

    /// Returns whether the rigid body is sleeping.
    pub fn is_sleeping(&self, entity: Entity) -> Option<bool> {
        self.get_body(entity).map(|b| b.is_sleeping())
    }

    /// Wake up a sleeping rigid body.
    pub fn wake_up(&mut self, entity: Entity) {
        if let Some(body) = self.get_body_mut(entity) {
            body.wake_up(true);
        }
    }

    /// Force a rigid body to sleep immediately.
    pub fn sleep(&mut self, entity: Entity) {
        if let Some(body) = self.get_body_mut(entity) {
            body.sleep();
        }
    }

    /// Returns the center of mass of the rigid body in world space.
    pub fn center_of_mass(&self, entity: Entity) -> Option<Vec3> {
        self.get_body(entity).map(|b| {
            let com = b.center_of_mass();
            Vec3::new(com.x, com.y, com.z)
        })
    }

    /// Insert a Rapier joint connecting two bodies and map it to an ECS entity.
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

    /// Remove a Rapier joint by ECS entity.
    pub fn remove_joint(&mut self, entity: Entity) {
        if let Some(handle) = self.entity_to_joint.remove(&entity) {
            self.impulse_joint_set.remove(handle, true);
        }
    }

    /// Returns whether a joint for the given entity already exists.
    pub fn has_joint(&self, entity: Entity) -> bool {
        self.entity_to_joint.contains_key(&entity)
    }

    /// Look up the Rapier joint handle for an ECS entity.
    pub fn lookup_joint(&self, entity: Entity) -> Option<ImpulseJointHandle> {
        self.entity_to_joint.get(&entity).copied()
    }

    /// Number of tracked joints.
    pub fn joint_count(&self) -> usize {
        self.entity_to_joint.len()
    }

    /// Step the Rapier physics simulation by one tick, then collect collision/trigger events.
    pub(crate) fn step_simulation(&mut self, gravity: &rapier3d::prelude::Vector) {
        self.pipeline.step(
            *gravity,
            &self.integration_parameters,
            &mut self.island_manager,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.rigid_body_set,
            &mut self.collider_set,
            &mut self.impulse_joint_set,
            &mut self.multibody_joint_set,
            &mut self.ccd_solver,
            &(),
            &(),
        );
        self.collect_events();
    }

    /// Produce a canonical key for an entity pair (smaller raw value first).
    fn pair_key(a: Entity, b: Entity) -> [u64; 2] {
        let ra = entity_to_u64(a);
        let rb = entity_to_u64(b);
        if ra <= rb {
            [ra, rb]
        } else {
            [rb, ra]
        }
    }

    /// Read the NarrowPhase and populate `pending_collision_events` and `pending_trigger_events`.
    ///
    /// Emits `Enter` on the first step a pair is in contact, `Stay` on every subsequent step
    /// while contact persists, and `Exit` on the first step after contact ceases.
    fn collect_events(&mut self) {
        self.event_collision_pairs_scratch.clear();
        self.event_trigger_pairs_scratch.clear();

        for pair in self.narrow_phase.contact_pairs() {
            let entity_a = match self.collider_to_entity.get(&pair.collider1) {
                Some(&e) => e,
                None => continue,
            };
            let entity_b = match self.collider_to_entity.get(&pair.collider2) {
                Some(&e) => e,
                None => continue,
            };

            if !pair.has_any_active_contact() {
                continue;
            }

            let key = Self::pair_key(entity_a, entity_b);
            self.event_collision_pairs_scratch.insert(key);

            let kind = if self.active_collisions.contains(&key) {
                CollisionEventKind::Stay
            } else {
                CollisionEventKind::Enter
            };

            let mut contact_points: SmallVec<[ContactPoint; 4]> = SmallVec::new();
            let mut total_normal_impulse = 0.0_f32;
            let mut total_tangent_impulse = Vec3::ZERO;

            for manifold in &pair.manifolds {
                let normal = vec3_from_rapier(manifold.data.normal);
                let (t1, t2) = normal.any_orthonormal_pair();
                for sc in &manifold.data.solver_contacts {
                    let position = Vec3::new(sc.point.x, sc.point.y, sc.point.z);
                    contact_points.push(ContactPoint {
                        position,
                        normal,
                        penetration: -sc.dist,
                        impulse: sc.warmstart_impulse,
                    });
                    total_normal_impulse += sc.warmstart_impulse;
                    total_tangent_impulse +=
                        t1 * sc.warmstart_tangent_impulse[0] + t2 * sc.warmstart_tangent_impulse[1];
                }
            }

            self.pending_collision_events.push(CollisionEvent {
                entity_a,
                entity_b,
                kind,
                contact_points,
                total_normal_impulse,
                total_tangent_impulse,
            });
        }

        for &key in &self.active_collisions {
            if !self.event_collision_pairs_scratch.contains(&key) {
                let ea = entity_from_u64(key[0]);
                let eb = entity_from_u64(key[1]);
                self.pending_collision_events.push(CollisionEvent {
                    entity_a: ea,
                    entity_b: eb,
                    kind: CollisionEventKind::Exit,
                    contact_points: SmallVec::new(),
                    total_normal_impulse: 0.0,
                    total_tangent_impulse: Vec3::ZERO,
                });
            }
        }

        for (h1, h2, intersecting) in self.narrow_phase.intersection_pairs() {
            if !intersecting {
                continue;
            }

            let entity_a = match self.collider_to_entity.get(&h1) {
                Some(&e) => e,
                None => continue,
            };
            let entity_b = match self.collider_to_entity.get(&h2) {
                Some(&e) => e,
                None => continue,
            };

            let key = Self::pair_key(entity_a, entity_b);
            self.event_trigger_pairs_scratch.insert(key);

            let kind = if self.active_triggers.contains(&key) {
                TriggerEventKind::Stay
            } else {
                TriggerEventKind::Enter
            };
            self.pending_trigger_events.push(TriggerEvent {
                entity_a,
                entity_b,
                kind,
            });
        }

        for &key in &self.active_triggers {
            if !self.event_trigger_pairs_scratch.contains(&key) {
                let ea = entity_from_u64(key[0]);
                let eb = entity_from_u64(key[1]);
                self.pending_trigger_events.push(TriggerEvent {
                    entity_a: ea,
                    entity_b: eb,
                    kind: TriggerEventKind::Exit,
                });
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

    /// Drain and return all pending collision events (Enter, Stay, Exit) since the last call.
    pub fn drain_collision_events(&mut self) -> Vec<CollisionEvent> {
        let mut drained = Vec::with_capacity(self.pending_collision_events.len());
        drained.extend(self.pending_collision_events.drain(..));
        drained
    }

    /// Drain and return all pending trigger events since the last call.
    pub fn drain_trigger_events(&mut self) -> Vec<TriggerEvent> {
        let mut drained = Vec::with_capacity(self.pending_trigger_events.len());
        drained.extend(self.pending_trigger_events.drain(..));
        drained
    }

    /// Drain and return all pending joint broken events since the last call.
    pub fn drain_joint_broken_events(&mut self) -> Vec<JointBrokenEvent> {
        let mut drained = Vec::with_capacity(self.pending_joint_broken_events.len());
        drained.extend(self.pending_joint_broken_events.drain(..));
        drained
    }

    fn make_layer_query_filter(layer_mask: u32) -> QueryFilter<'static> {
        if layer_mask == u32::MAX {
            QueryFilter::default()
        } else {
            let group = Group::from_bits_retain(layer_mask);
            QueryFilter::default().groups(InteractionGroups::new(
                Group::ALL,
                group,
                InteractionTestMode::And,
            ))
        }
    }

    fn make_query_filter(&self, query: PhysicsQueryFilter) -> QueryFilter<'static> {
        let mut filter = Self::make_layer_query_filter(query.layer_mask);

        filter = match query.trigger_mode {
            QueryTriggerMode::Ignore => filter.exclude_sensors(),
            QueryTriggerMode::Only => filter.exclude_solids(),
            QueryTriggerMode::UseGlobal | QueryTriggerMode::Collide => filter,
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
        query: PhysicsQueryFilter,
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

    fn query_shape_to_rapier(shape: &QueryShape) -> SharedShape {
        match shape {
            QueryShape::Sphere { radius } => SharedShape::ball(*radius),
            QueryShape::Box { half_extents } => {
                SharedShape::cuboid(half_extents.x, half_extents.y, half_extents.z)
            }
            QueryShape::Capsule {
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
    ) -> Option<PhysicsHit> {
        self.raycast_query(
            origin,
            direction,
            max_distance,
            PhysicsQueryFilter::from_layer_mask(layer_mask),
        )
    }

    pub fn raycast_query(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter,
    ) -> Option<PhysicsHit> {
        self.raycast_all_query(origin, direction, max_distance, query)
            .into_iter()
            .next()
    }

    fn raycast_all_unsorted_query(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter,
    ) -> Vec<PhysicsHit> {
        let dir_length = direction.length();
        if dir_length < 1e-10 {
            return Vec::new();
        }
        let dir_normalized = direction / dir_length;

        let filter = self.make_query_filter(query);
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
                Some(PhysicsHit {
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
    ) -> Vec<PhysicsHit> {
        self.raycast_all_query(
            origin,
            direction,
            max_distance,
            PhysicsQueryFilter::from_layer_mask(layer_mask),
        )
    }

    pub fn raycast_all_query(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter,
    ) -> Vec<PhysicsHit> {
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
        shape: &QueryShape,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        layer_mask: u32,
    ) -> Option<PhysicsHit> {
        self.shapecast_query(
            shape,
            origin,
            Quat::IDENTITY,
            direction,
            max_distance,
            PhysicsQueryFilter::from_layer_mask(layer_mask),
        )
    }

    pub fn shapecast_query(
        &self,
        shape: &QueryShape,
        origin: Vec3,
        rotation: Quat,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter,
    ) -> Option<PhysicsHit> {
        let dir_length = direction.length();
        if dir_length < 1e-10 {
            return None;
        }
        let dir_normalized = direction / dir_length;

        let filter = self.make_query_filter(query);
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
                Some(PhysicsHit {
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
        shape: &QueryShape,
        origin: Vec3,
        rotation: Quat,
        skin_width: f32,
        layer_mask: u32,
    ) -> Vec3 {
        use rapier3d::parry::query::contact;

        let filter = self.make_query_filter(PhysicsQueryFilter::from_layer_mask(layer_mask));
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
    pub fn overlap_sphere(&self, center: Vec3, radius: f32, layer_mask: u32) -> Vec<OverlapHit> {
        self.overlap_sphere_query(
            center,
            radius,
            PhysicsQueryFilter::from_layer_mask(layer_mask),
        )
    }

    pub fn overlap_sphere_query(
        &self,
        center: Vec3,
        radius: f32,
        query: PhysicsQueryFilter,
    ) -> Vec<OverlapHit> {
        let filter = self.make_query_filter(query);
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
                Some(OverlapHit { entity: *entity })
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
    ) -> Vec<OverlapHit> {
        self.overlap_box_query(
            center,
            half_extents,
            rotation,
            PhysicsQueryFilter::from_layer_mask(layer_mask),
        )
    }

    pub fn overlap_box_query(
        &self,
        center: Vec3,
        half_extents: Vec3,
        rotation: Quat,
        query: PhysicsQueryFilter,
    ) -> Vec<OverlapHit> {
        let filter = self.make_query_filter(query);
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
                Some(OverlapHit { entity: *entity })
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
        query: PhysicsQueryFilter,
    ) -> Vec<OverlapHit> {
        let filter = self.make_query_filter(query);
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
                Some(OverlapHit { entity: *entity })
            })
            .collect()
    }

    /// Find all colliders containing a point.
    pub fn point_inside(&self, point: Vec3, layer_mask: u32) -> Vec<OverlapHit> {
        let filter = Self::make_layer_query_filter(layer_mask);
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
                Some(OverlapHit { entity: *entity })
            })
            .collect()
    }

    /// Compute the effective friction and restitution for a contact pair between two materials.
    ///
    /// Returns `(friction, restitution)` resolved according to each material's combine mode.
    pub fn compute_contact_material(
        mat_a: &crate::components::PhysicsMaterial,
        mat_b: &crate::components::PhysicsMaterial,
    ) -> (f32, f32) {
        let friction = crate::components::PhysicsMaterial::resolve_friction(mat_a, mat_b);
        let restitution = crate::components::PhysicsMaterial::resolve_restitution(mat_a, mat_b);
        (friction, restitution)
    }

    /// Set the next target position for a kinematic body.
    ///
    /// The body will be moved to `target` over the next fixed step. No-op for non-kinematic bodies.
    pub fn move_position(&mut self, entity: Entity, target: Vec3) {
        if let Some(body) = self.get_body_mut(entity) {
            if body.is_kinematic() {
                let mut pos = *body.next_position();
                pos.translation = target;
                body.set_next_kinematic_position(pos);
            }
        }
    }

    /// Set the next target rotation for a kinematic body.
    ///
    /// The body will be rotated to `target` over the next fixed step. No-op for non-kinematic bodies.
    pub fn move_rotation(&mut self, entity: Entity, target: Quat) {
        if let Some(body) = self.get_body_mut(entity) {
            if body.is_kinematic() {
                let mut pos = *body.next_position();
                pos.rotation = target;
                body.set_next_kinematic_position(pos);
            }
        }
    }

    /// Attach a child collider to an existing body, mapping it to `child_entity`.
    ///
    /// This is the building block for compound collider patterns where child entities carry
    /// colliders that belong to a parent rigid body. Returns the collider handle if the parent
    /// body exists, or `None` otherwise.
    pub fn attach_child_collider(
        &mut self,
        child_entity: Entity,
        parent_entity: Entity,
        collider: Collider,
    ) -> Option<ColliderHandle> {
        let body_handle = self.entity_to_body.get(&parent_entity).copied()?;
        let handle =
            self.collider_set
                .insert_with_parent(collider, body_handle, &mut self.rigid_body_set);
        self.entity_to_collider.insert(child_entity, handle);
        self.collider_to_entity.insert(handle, child_entity);
        Some(handle)
    }
}

impl Default for PhysicsWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for PhysicsWorld {}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_dynamic_body() -> RigidBody {
        RigidBodyBuilder::dynamic().build()
    }

    fn make_static_body() -> RigidBody {
        RigidBodyBuilder::fixed().build()
    }

    fn make_ball_collider(radius: f32) -> Collider {
        ColliderBuilder::ball(radius).build()
    }

    #[test]
    fn new_world_is_empty() {
        let world = PhysicsWorld::new();
        assert_eq!(world.body_count(), 0);
        assert_eq!(world.collider_count(), 0);
    }

    #[test]
    fn insert_body_creates_mapping() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(1, 1);
        let body = make_dynamic_body();
        let handle = world.insert_body(entity, body);
        assert_eq!(world.body_count(), 1);
        assert_eq!(world.lookup_body(entity), Some(handle));
        assert_eq!(world.lookup_entity_by_body(handle), Some(entity));
    }

    #[test]
    fn insert_collider_creates_mapping() {
        let mut world = PhysicsWorld::new();
        let body_entity = Entity::new(1, 1);
        let collider_entity = Entity::new(2, 1);
        let body_handle = world.insert_body(body_entity, make_dynamic_body());
        let collider_handle =
            world.insert_collider(collider_entity, make_ball_collider(1.0), body_handle);
        assert_eq!(world.collider_count(), 1);
        assert_eq!(
            world.lookup_collider(collider_entity),
            Some(collider_handle)
        );
        assert_eq!(
            world.lookup_entity_by_collider(collider_handle),
            Some(collider_entity)
        );
    }

    #[test]
    fn insert_standalone_collider() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(1, 1);
        let handle = world.insert_collider_standalone(entity, make_ball_collider(2.0));
        assert_eq!(world.collider_count(), 1);
        assert_eq!(world.lookup_collider(entity), Some(handle));
    }

    #[test]
    fn remove_body_cleans_up_mappings() {
        let mut world = PhysicsWorld::new();
        let body_entity = Entity::new(1, 1);
        let collider_entity = Entity::new(2, 1);
        let body_handle = world.insert_body(body_entity, make_dynamic_body());
        world.insert_collider(collider_entity, make_ball_collider(1.0), body_handle);

        world.remove_body(body_entity);
        assert_eq!(world.body_count(), 0);
        assert_eq!(world.collider_count(), 0);
        assert!(world.lookup_body(body_entity).is_none());
        assert!(world.lookup_collider(collider_entity).is_none());
    }

    #[test]
    fn remove_collider_only() {
        let mut world = PhysicsWorld::new();
        let body_entity = Entity::new(1, 1);
        let collider_entity = Entity::new(2, 1);
        let body_handle = world.insert_body(body_entity, make_dynamic_body());
        world.insert_collider(collider_entity, make_ball_collider(1.0), body_handle);

        world.remove_collider(collider_entity);
        assert_eq!(world.body_count(), 1);
        assert_eq!(world.collider_count(), 0);
        assert!(world.lookup_body(body_entity).is_some());
    }

    #[test]
    fn remove_nonexistent_body_is_noop() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(99, 1);
        world.remove_body(entity);
        assert_eq!(world.body_count(), 0);
    }

    #[test]
    fn remove_nonexistent_collider_is_noop() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(99, 1);
        world.remove_collider(entity);
        assert_eq!(world.collider_count(), 0);
    }

    #[test]
    fn get_body_by_entity() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(1, 1);
        world.insert_body(entity, make_dynamic_body());
        assert!(world.get_body(entity).is_some());
        assert!(world.get_body(Entity::new(99, 1)).is_none());
    }

    #[test]
    fn get_body_mut_by_entity() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(1, 1);
        world.insert_body(entity, make_dynamic_body());
        let body = world.get_body_mut(entity).unwrap();
        body.set_gravity_scale(0.5, true);
        assert_eq!(world.get_body(entity).unwrap().gravity_scale(), 0.5);
    }

    #[test]
    fn multiple_bodies_coexist() {
        let mut world = PhysicsWorld::new();
        let e1 = Entity::new(1, 1);
        let e2 = Entity::new(2, 1);
        let e3 = Entity::new(3, 1);
        world.insert_body(e1, make_dynamic_body());
        world.insert_body(e2, make_static_body());
        world.insert_body(e3, make_dynamic_body());
        assert_eq!(world.body_count(), 3);

        world.remove_body(e2);
        assert_eq!(world.body_count(), 2);
        assert!(world.lookup_body(e1).is_some());
        assert!(world.lookup_body(e2).is_none());
        assert!(world.lookup_body(e3).is_some());
    }

    #[test]
    fn multiple_colliders_on_one_body() {
        let mut world = PhysicsWorld::new();
        let body_entity = Entity::new(1, 1);
        let c1_entity = Entity::new(2, 1);
        let c2_entity = Entity::new(3, 1);
        let body_handle = world.insert_body(body_entity, make_dynamic_body());
        world.insert_collider(c1_entity, make_ball_collider(1.0), body_handle);
        world.insert_collider(c2_entity, make_ball_collider(0.5), body_handle);
        assert_eq!(world.collider_count(), 2);

        world.remove_body(body_entity);
        assert_eq!(world.collider_count(), 0);
    }

    #[test]
    fn lookup_missing_entities_return_none() {
        let world = PhysicsWorld::new();
        let entity = Entity::new(1, 1);
        assert!(world.lookup_body(entity).is_none());
        assert!(world.lookup_collider(entity).is_none());
    }

    #[test]
    fn default_is_same_as_new() {
        let world = PhysicsWorld::default();
        assert_eq!(world.body_count(), 0);
        assert_eq!(world.collider_count(), 0);
    }

    fn zero_gravity() -> Vector {
        Vector::new(0.0, 0.0, 0.0)
    }

    fn step_world(world: &mut PhysicsWorld, steps: u32) {
        let g = zero_gravity();
        world.integration_parameters.dt = 1.0 / 60.0;
        for _ in 0..steps {
            world.step_simulation(&g);
        }
    }

    fn make_overlapping_world() -> (PhysicsWorld, Entity, Entity) {
        let mut world = PhysicsWorld::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);

        let body_a = RigidBodyBuilder::dynamic()
            .translation(Vector::new(0.0, 0.0, 0.0))
            .gravity_scale(0.0)
            .build();
        let body_b = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.9, 0.0, 0.0))
            .build();

        let ha = world.insert_body(ea, body_a);
        let hb = world.insert_body(eb, body_b);

        let ca = ColliderBuilder::ball(1.0).restitution(0.0).build();
        let cb = ColliderBuilder::ball(1.0).restitution(0.0).build();
        world.insert_collider(ea, ca, ha);
        world.insert_collider(eb, cb, hb);

        (world, ea, eb)
    }

    #[test]
    fn collision_event_generated_for_overlapping_bodies() {
        let (mut world, ea, eb) = make_overlapping_world();
        step_world(&mut world, 3);
        let events = world.drain_collision_events();
        assert!(
            !events.is_empty(),
            "expected at least one collision event for overlapping bodies"
        );
        let has_pair = events.iter().any(|e| {
            (e.entity_a == ea && e.entity_b == eb) || (e.entity_a == eb && e.entity_b == ea)
        });
        assert!(
            has_pair,
            "collision event should involve the two overlapping entities"
        );
    }

    #[test]
    fn drain_collision_events_clears_buffer() {
        let (mut world, _, _) = make_overlapping_world();
        step_world(&mut world, 3);
        let first = world.drain_collision_events();
        assert!(!first.is_empty());
        let second = world.drain_collision_events();
        assert!(second.is_empty(), "drain should clear the buffer");
    }

    #[test]
    fn drain_trigger_events_clears_buffer() {
        let mut world = PhysicsWorld::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);

        let ha = world.insert_body(
            ea,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.0, 0.0, 0.0))
                .build(),
        );
        let hb = world.insert_body(
            eb,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.5, 0.0, 0.0))
                .build(),
        );

        world.insert_collider(ea, ColliderBuilder::ball(1.0).sensor(true).build(), ha);
        world.insert_collider(eb, ColliderBuilder::ball(1.0).sensor(true).build(), hb);

        step_world(&mut world, 2);
        let first = world.drain_trigger_events();
        assert!(!first.is_empty(), "should have trigger enter events");
        let second = world.drain_trigger_events();
        assert!(second.is_empty(), "drain should clear the buffer");
    }

    #[test]
    fn collision_enter_only_fires_once() {
        let (mut world, _, _) = make_overlapping_world();

        step_world(&mut world, 2);
        let first_events = world.drain_collision_events();
        let enter_count = first_events
            .iter()
            .filter(|e| e.kind == CollisionEventKind::Enter)
            .count();
        assert!(enter_count >= 1, "expected at least one Enter event");

        step_world(&mut world, 2);
        let second_events = world.drain_collision_events();
        let second_enter_count = second_events
            .iter()
            .filter(|e| e.kind == CollisionEventKind::Enter)
            .count();
        assert_eq!(
            second_enter_count, 0,
            "Enter event should only fire once while contact is sustained"
        );
        let stay_count = second_events
            .iter()
            .filter(|e| e.kind == CollisionEventKind::Stay)
            .count();
        assert!(
            stay_count >= 1,
            "Stay events should fire while contact is sustained"
        );
    }

    fn make_trigger_world() -> (PhysicsWorld, Entity, Entity) {
        let mut world = PhysicsWorld::new();
        let ea = Entity::new(10, 1);
        let eb = Entity::new(11, 1);

        let ha = world.insert_body(
            ea,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.0, 0.0, 0.0))
                .build(),
        );
        let hb = world.insert_body(
            eb,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.5, 0.0, 0.0))
                .build(),
        );

        world.insert_collider(ea, ColliderBuilder::ball(1.0).sensor(true).build(), ha);
        world.insert_collider(eb, ColliderBuilder::ball(1.0).sensor(true).build(), hb);

        (world, ea, eb)
    }

    #[test]
    fn trigger_enter_event_for_overlapping_triggers() {
        let (mut world, _, _) = make_trigger_world();
        step_world(&mut world, 2);
        let events = world.drain_trigger_events();
        assert!(!events.is_empty(), "expected trigger enter event");
        let enter = events.iter().find(|e| e.kind == TriggerEventKind::Enter);
        assert!(enter.is_some(), "should have an Enter trigger event");
    }

    #[test]
    fn trigger_enter_only_fires_once() {
        let (mut world, _, _) = make_trigger_world();

        step_world(&mut world, 2);
        let first = world.drain_trigger_events();
        assert!(!first.is_empty());

        step_world(&mut world, 2);
        let second = world.drain_trigger_events();
        let second_enters: Vec<_> = second
            .iter()
            .filter(|e| e.kind == TriggerEventKind::Enter)
            .collect();
        assert!(
            second_enters.is_empty(),
            "Enter should not repeat while overlapping"
        );
    }

    #[test]
    fn collect_events_reuses_pair_scratch_sets() {
        let mut world = PhysicsWorld::new();

        let collision_a = Entity::new(20, 1);
        let collision_b = Entity::new(21, 1);
        let body_a = world.insert_body(
            collision_a,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.0, 0.0, 0.0))
                .build(),
        );
        let body_b = world.insert_body(
            collision_b,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.5, 0.0, 0.0))
                .build(),
        );
        world.insert_collider(collision_a, ColliderBuilder::ball(1.0).build(), body_a);
        world.insert_collider(collision_b, ColliderBuilder::ball(1.0).build(), body_b);

        let trigger_a = Entity::new(22, 1);
        let trigger_b = Entity::new(23, 1);
        let trigger_body_a = world.insert_body(
            trigger_a,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(10.0, 0.0, 0.0))
                .build(),
        );
        let trigger_body_b = world.insert_body(
            trigger_b,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(10.5, 0.0, 0.0))
                .build(),
        );
        world.insert_collider(
            trigger_a,
            ColliderBuilder::ball(1.0).sensor(true).build(),
            trigger_body_a,
        );
        world.insert_collider(
            trigger_b,
            ColliderBuilder::ball(1.0).sensor(true).build(),
            trigger_body_b,
        );

        step_world(&mut world, 2);
        assert!(world
            .pending_collision_events
            .iter()
            .any(|event| matches!(event.kind, CollisionEventKind::Enter)));
        assert!(world
            .pending_trigger_events
            .iter()
            .any(|event| matches!(event.kind, TriggerEventKind::Enter)));
        let collision_scratch_capacity = world.event_collision_pairs_scratch.capacity();
        let trigger_scratch_capacity = world.event_trigger_pairs_scratch.capacity();
        assert!(collision_scratch_capacity >= world.active_collisions.len());
        assert!(trigger_scratch_capacity >= world.active_triggers.len());
        assert!(world.event_collision_pairs_scratch.is_empty());
        assert!(world.event_trigger_pairs_scratch.is_empty());
        world.pending_collision_events.clear();
        world.pending_trigger_events.clear();

        step_world(&mut world, 1);
        assert_eq!(
            world.event_collision_pairs_scratch.capacity(),
            collision_scratch_capacity
        );
        assert_eq!(
            world.event_trigger_pairs_scratch.capacity(),
            trigger_scratch_capacity
        );
        assert!(world.event_collision_pairs_scratch.is_empty());
        assert!(world.event_trigger_pairs_scratch.is_empty());
        assert!(world
            .pending_collision_events
            .iter()
            .any(|event| matches!(event.kind, CollisionEventKind::Stay)));
        assert!(world
            .pending_trigger_events
            .iter()
            .any(|event| matches!(event.kind, TriggerEventKind::Stay)));
    }

    #[test]
    fn layer_filtering_blocks_non_colliding_layers() {
        let mut world = PhysicsWorld::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);

        let ha = world.insert_body(
            ea,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.0, 0.0, 0.0))
                .build(),
        );
        let hb = world.insert_body(
            eb,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.9, 0.0, 0.0))
                .build(),
        );

        let groups_a =
            InteractionGroups::new(Group::GROUP_1, Group::GROUP_1, InteractionTestMode::And);
        let groups_b =
            InteractionGroups::new(Group::GROUP_2, Group::GROUP_2, InteractionTestMode::And);

        world.insert_collider(
            ea,
            ColliderBuilder::ball(1.0)
                .collision_groups(groups_a)
                .build(),
            ha,
        );
        world.insert_collider(
            eb,
            ColliderBuilder::ball(1.0)
                .collision_groups(groups_b)
                .build(),
            hb,
        );

        step_world(&mut world, 5);
        let events = world.drain_collision_events();
        assert!(
            events.is_empty(),
            "non-colliding layers should produce no collision events, got {}",
            events.len()
        );
    }

    #[test]
    fn layer_filtering_allows_colliding_layers() {
        let mut world = PhysicsWorld::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);

        let ha = world.insert_body(
            ea,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.0, 0.0, 0.0))
                .build(),
        );
        let hb = world.insert_body(
            eb,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.9, 0.0, 0.0))
                .build(),
        );

        let groups_a =
            InteractionGroups::new(Group::GROUP_1, Group::GROUP_2, InteractionTestMode::And);
        let groups_b =
            InteractionGroups::new(Group::GROUP_2, Group::GROUP_1, InteractionTestMode::And);

        world.insert_collider(
            ea,
            ColliderBuilder::ball(1.0)
                .collision_groups(groups_a)
                .build(),
            ha,
        );
        world.insert_collider(
            eb,
            ColliderBuilder::ball(1.0)
                .collision_groups(groups_b)
                .build(),
            hb,
        );

        step_world(&mut world, 3);
        let events = world.drain_collision_events();
        assert!(
            !events.is_empty(),
            "compatible layers should produce collision events"
        );
    }

    #[test]
    fn pending_events_accessible_without_drain() {
        let (mut world, _, _) = make_overlapping_world();
        step_world(&mut world, 3);
        assert!(
            !world.pending_collision_events.is_empty(),
            "pending_collision_events should be accessible directly"
        );
    }

    #[test]
    fn event_vector_drains_reuse_pending_event_capacity() {
        let mut world = PhysicsWorld::new();
        let a = Entity::new(1, 1);
        let b = Entity::new(2, 1);

        world.pending_collision_events.reserve(4);
        world.pending_trigger_events.reserve(4);
        world.pending_joint_broken_events.reserve(4);
        let capacities = (
            world.pending_collision_events.capacity(),
            world.pending_trigger_events.capacity(),
            world.pending_joint_broken_events.capacity(),
        );

        world.pending_collision_events.push(CollisionEvent {
            entity_a: a,
            entity_b: b,
            kind: CollisionEventKind::Enter,
            contact_points: SmallVec::new(),
            total_normal_impulse: 0.0,
            total_tangent_impulse: Vec3::ZERO,
        });
        world.pending_trigger_events.push(TriggerEvent {
            entity_a: a,
            entity_b: b,
            kind: TriggerEventKind::Enter,
        });
        world.pending_joint_broken_events.push(JointBrokenEvent {
            joint_entity: Entity::new(3, 1),
            body_a: a,
            body_b: b,
            breaking_force: 1.0,
            breaking_torque: 0.0,
        });

        assert_eq!(world.drain_collision_events().len(), 1);
        assert_eq!(world.drain_trigger_events().len(), 1);
        assert_eq!(world.drain_joint_broken_events().len(), 1);

        assert!(world.pending_collision_events.is_empty());
        assert!(world.pending_trigger_events.is_empty());
        assert!(world.pending_joint_broken_events.is_empty());
        assert_eq!(world.pending_collision_events.capacity(), capacities.0);
        assert_eq!(world.pending_trigger_events.capacity(), capacities.1);
        assert_eq!(world.pending_joint_broken_events.capacity(), capacities.2);
    }

    use crate::queries::{PhysicsQueryFilter, QueryShape, QueryTriggerMode};
    use glam::Vec3;

    fn make_query_world() -> (PhysicsWorld, Entity) {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(42, 1);

        let body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 10.0))
            .build();
        let body_handle = world.insert_body(entity, body);
        let collider = ColliderBuilder::ball(1.0).build();
        world.insert_collider(entity, collider, body_handle);

        step_world(&mut world, 1);
        (world, entity)
    }

    #[test]
    fn center_of_mass_returns_world_space_position() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(11, 1);
        let body_handle = world.insert_body(
            entity,
            RigidBodyBuilder::dynamic()
                .translation(Vector::new(2.0, 3.0, 4.0))
                .build(),
        );
        world.insert_collider(entity, ColliderBuilder::ball(1.0).build(), body_handle);

        assert_eq!(world.center_of_mass(entity), Some(Vec3::new(2.0, 3.0, 4.0)));
    }

    #[test]
    fn raycast_hit_returns_entity() {
        let (world, entity) = make_query_world();
        let hit = world.raycast(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            100.0,
            u32::MAX,
        );
        assert!(hit.is_some(), "expected a raycast hit");
        let hit = hit.unwrap();
        assert_eq!(hit.entity, entity);
        assert!(
            hit.distance > 0.0 && hit.distance < 100.0,
            "distance was {}",
            hit.distance
        );
    }

    #[test]
    fn raycast_miss_returns_none() {
        let (world, _) = make_query_world();
        let hit = world.raycast(
            Vec3::new(0.0, 100.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            100.0,
            u32::MAX,
        );
        assert!(
            hit.is_none(),
            "expected no hit for ray aimed away from body"
        );
    }

    #[test]
    fn raycast_returns_closer_hit_first() {
        let mut world = PhysicsWorld::new();
        let e_near = Entity::new(10, 1);
        let e_far = Entity::new(11, 1);

        let near_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let far_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 15.0))
            .build();
        let near_handle = world.insert_body(e_near, near_body);
        let far_handle = world.insert_body(e_far, far_body);
        world.insert_collider(e_near, ColliderBuilder::ball(0.5).build(), near_handle);
        world.insert_collider(e_far, ColliderBuilder::ball(0.5).build(), far_handle);

        step_world(&mut world, 1);

        let hit = world.raycast(Vec3::ZERO, Vec3::Z, 100.0, u32::MAX);
        assert!(hit.is_some());
        let hit = hit.unwrap();
        assert_eq!(hit.entity, e_near, "first hit should be the closer body");
    }

    #[test]
    fn raycast_all_returns_multiple_hits() {
        let mut world = PhysicsWorld::new();
        let e1 = Entity::new(10, 1);
        let e2 = Entity::new(11, 1);

        let body1 = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let body2 = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 15.0))
            .build();
        let h1 = world.insert_body(e1, body1);
        let h2 = world.insert_body(e2, body2);
        world.insert_collider(e1, ColliderBuilder::ball(0.5).build(), h1);
        world.insert_collider(e2, ColliderBuilder::ball(0.5).build(), h2);

        step_world(&mut world, 1);

        let hits = world.raycast_all(Vec3::ZERO, Vec3::Z, 100.0, u32::MAX);
        assert_eq!(hits.len(), 2, "expected two hits, got {}", hits.len());
        assert!(
            hits[0].distance <= hits[1].distance,
            "hits should be sorted by distance"
        );
    }

    #[test]
    fn raycast_query_trigger_modes_filter_sensors() {
        let mut world = PhysicsWorld::new();
        let sensor_entity = Entity::new(20, 1);
        let solid_entity = Entity::new(21, 1);

        let sensor_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let solid_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 10.0))
            .build();
        let sensor_handle = world.insert_body(sensor_entity, sensor_body);
        let solid_handle = world.insert_body(solid_entity, solid_body);

        world.insert_collider(
            sensor_entity,
            ColliderBuilder::ball(0.5).sensor(true).build(),
            sensor_handle,
        );
        world.insert_collider(
            solid_entity,
            ColliderBuilder::ball(0.5).build(),
            solid_handle,
        );

        step_world(&mut world, 1);

        let trigger_only = world
            .raycast_query(
                Vec3::ZERO,
                Vec3::Z,
                100.0,
                PhysicsQueryFilter {
                    trigger_mode: QueryTriggerMode::Only,
                    ..PhysicsQueryFilter::default()
                },
            )
            .expect("expected sensor hit");
        assert_eq!(trigger_only.entity, sensor_entity);

        let trigger_ignored = world
            .raycast_query(
                Vec3::ZERO,
                Vec3::Z,
                100.0,
                PhysicsQueryFilter {
                    trigger_mode: QueryTriggerMode::Ignore,
                    ..PhysicsQueryFilter::default()
                },
            )
            .expect("expected solid hit");
        assert_eq!(trigger_ignored.entity, solid_entity);
    }

    #[test]
    fn raycast_query_ignore_entity_skips_ignored_body() {
        let mut world = PhysicsWorld::new();
        let near_entity = Entity::new(22, 1);
        let far_entity = Entity::new(23, 1);

        let near_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let far_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 10.0))
            .build();
        let near_handle = world.insert_body(near_entity, near_body);
        let far_handle = world.insert_body(far_entity, far_body);
        world.insert_collider(near_entity, ColliderBuilder::ball(0.5).build(), near_handle);
        world.insert_collider(far_entity, ColliderBuilder::ball(0.5).build(), far_handle);
        step_world(&mut world, 1);

        let hit = world
            .raycast_query(
                Vec3::ZERO,
                Vec3::Z,
                100.0,
                PhysicsQueryFilter {
                    ignore_entity: Some(near_entity),
                    ..PhysicsQueryFilter::default()
                },
            )
            .expect("expected far body hit after ignoring near body");

        assert_eq!(hit.entity, far_entity);
    }

    #[test]
    fn raycast_query_hit_backfaces_controls_trimesh_backfaces() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(24, 1);
        let body = RigidBodyBuilder::fixed().build();
        let body_handle = world.insert_body(entity, body);
        let collider = ColliderBuilder::trimesh(
            vec![
                Vector::new(-1.0, -1.0, 5.0),
                Vector::new(1.0, -1.0, 5.0),
                Vector::new(0.0, 1.0, 5.0),
            ],
            vec![[0, 1, 2]],
        )
        .expect("valid test triangle mesh")
        .build();
        world.insert_collider(entity, collider, body_handle);
        step_world(&mut world, 1);

        let backface_filtered = world.raycast_query(
            Vec3::ZERO,
            Vec3::Z,
            100.0,
            PhysicsQueryFilter {
                hit_backfaces: false,
                ..PhysicsQueryFilter::default()
            },
        );
        let backface_included = world.raycast_query(
            Vec3::ZERO,
            Vec3::Z,
            100.0,
            PhysicsQueryFilter {
                hit_backfaces: true,
                ..PhysicsQueryFilter::default()
            },
        );

        assert!(
            backface_filtered.is_none(),
            "ray from the triangle back side should be filtered"
        );
        assert_eq!(backface_included.unwrap().entity, entity);
    }

    #[test]
    fn shapecast_hit_returns_entity() {
        let (world, entity) = make_query_world();
        let shape = QueryShape::Sphere { radius: 0.5 };
        let hit = world.shapecast(&shape, Vec3::ZERO, Vec3::Z, 100.0, u32::MAX);
        assert!(hit.is_some(), "expected a shapecast hit");
        assert_eq!(hit.unwrap().entity, entity);
    }

    #[test]
    fn overlap_sphere_finds_body() {
        let (world, entity) = make_query_world();
        let hits = world.overlap_sphere(Vec3::new(0.0, 0.0, 10.0), 0.5, u32::MAX);
        assert!(!hits.is_empty(), "expected overlap hit at body center");
        assert!(hits.iter().any(|h| h.entity == entity));
    }

    #[test]
    fn overlap_sphere_misses_distant_body() {
        let (world, _) = make_query_world();
        let hits = world.overlap_sphere(Vec3::new(100.0, 100.0, 100.0), 0.1, u32::MAX);
        assert!(hits.is_empty(), "expected no overlap hit far from any body");
    }

    #[test]
    fn overlap_query_trigger_modes_filter_sensors() {
        let mut world = PhysicsWorld::new();
        let sensor_entity = Entity::new(25, 1);
        let solid_entity = Entity::new(26, 1);

        let sensor_handle = world.insert_body(sensor_entity, RigidBodyBuilder::fixed().build());
        let solid_handle = world.insert_body(solid_entity, RigidBodyBuilder::fixed().build());
        world.insert_collider(
            sensor_entity,
            ColliderBuilder::ball(0.5).sensor(true).build(),
            sensor_handle,
        );
        world.insert_collider(
            solid_entity,
            ColliderBuilder::ball(0.5).build(),
            solid_handle,
        );
        step_world(&mut world, 1);

        let triggers = world.overlap_sphere_query(
            Vec3::ZERO,
            1.0,
            PhysicsQueryFilter {
                trigger_mode: QueryTriggerMode::Only,
                ..PhysicsQueryFilter::default()
            },
        );
        assert_eq!(triggers.len(), 1);
        assert_eq!(triggers[0].entity, sensor_entity);

        let solids = world.overlap_sphere_query(
            Vec3::ZERO,
            1.0,
            PhysicsQueryFilter {
                trigger_mode: QueryTriggerMode::Ignore,
                ..PhysicsQueryFilter::default()
            },
        );
        assert_eq!(solids.len(), 1);
        assert_eq!(solids[0].entity, solid_entity);
    }

    #[test]
    fn overlap_query_ignore_entity_skips_ignored_body() {
        let mut world = PhysicsWorld::new();
        let ignored = Entity::new(27, 1);
        let included = Entity::new(28, 1);

        let ignored_handle = world.insert_body(ignored, RigidBodyBuilder::fixed().build());
        let included_handle = world.insert_body(included, RigidBodyBuilder::fixed().build());
        world.insert_collider(ignored, ColliderBuilder::ball(0.5).build(), ignored_handle);
        world.insert_collider(
            included,
            ColliderBuilder::ball(0.5).build(),
            included_handle,
        );
        step_world(&mut world, 1);

        let hits = world.overlap_sphere_query(
            Vec3::ZERO,
            1.0,
            PhysicsQueryFilter {
                ignore_entity: Some(ignored),
                ..PhysicsQueryFilter::default()
            },
        );

        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entity, included);
    }

    #[test]
    fn overlap_box_finds_body() {
        let (world, entity) = make_query_world();
        let hits = world.overlap_box(
            Vec3::new(0.0, 0.0, 10.0),
            Vec3::splat(2.0),
            glam::Quat::IDENTITY,
            u32::MAX,
        );
        assert!(!hits.is_empty(), "expected overlap hit");
        assert!(hits.iter().any(|h| h.entity == entity));
    }

    #[test]
    fn overlap_box_query_uses_rotation() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(50, 1);
        let body = RigidBodyBuilder::fixed()
            .translation(Vector::new(1.0, 1.0, 0.0))
            .build();
        let body_handle = world.insert_body(entity, body);
        world.insert_collider(entity, ColliderBuilder::ball(0.05).build(), body_handle);
        step_world(&mut world, 1);

        let query = PhysicsQueryFilter::default();
        let unrotated =
            world.overlap_box_query(Vec3::ZERO, Vec3::new(1.5, 0.2, 0.2), Quat::IDENTITY, query);
        assert!(unrotated.is_empty(), "unrotated narrow box should miss");

        let rotated = world.overlap_box_query(
            Vec3::ZERO,
            Vec3::new(1.5, 0.2, 0.2),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_4),
            query,
        );
        assert!(
            rotated.iter().any(|h| h.entity == entity),
            "rotated narrow box should hit the diagonal body"
        );
    }

    #[test]
    fn overlap_capsule_query_returns_all_rotated_hits() {
        let mut world = PhysicsWorld::new();
        let left = Entity::new(60, 1);
        let right = Entity::new(61, 1);

        let left_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(-1.0, 0.0, 0.0))
            .build();
        let right_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(1.0, 0.0, 0.0))
            .build();
        let left_handle = world.insert_body(left, left_body);
        let right_handle = world.insert_body(right, right_body);
        world.insert_collider(left, ColliderBuilder::ball(0.1).build(), left_handle);
        world.insert_collider(right, ColliderBuilder::ball(0.1).build(), right_handle);

        step_world(&mut world, 1);

        let hits = world.overlap_capsule_query(
            Vec3::ZERO,
            1.25,
            0.2,
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
            PhysicsQueryFilter::default(),
        );
        assert!(hits.iter().any(|h| h.entity == left));
        assert!(hits.iter().any(|h| h.entity == right));
    }

    #[test]
    fn point_inside_finds_body() {
        let (world, entity) = make_query_world();
        let hits = world.point_inside(Vec3::new(0.0, 0.0, 10.0), u32::MAX);
        assert!(!hits.is_empty(), "expected point-inside hit at body center");
        assert!(hits.iter().any(|h| h.entity == entity));
    }

    #[test]
    fn point_inside_misses_outside() {
        let (world, _) = make_query_world();
        let hits = world.point_inside(Vec3::new(50.0, 50.0, 50.0), u32::MAX);
        assert!(
            hits.is_empty(),
            "expected no hit for point far from any body"
        );
    }

    use crate::components::{CombineMode, PhysicsMaterial};

    fn make_kinematic_body() -> RigidBody {
        RigidBodyBuilder::kinematic_position_based().build()
    }

    #[test]
    fn ccd_disabled_by_default() {
        let body = RigidBodyBuilder::dynamic().build();
        assert!(!body.is_ccd_enabled(), "CCD should be off by default");
    }

    #[test]
    fn ccd_enabled_when_set() {
        let body = RigidBodyBuilder::dynamic().ccd_enabled(true).build();
        assert!(
            body.is_ccd_enabled(),
            "CCD should be on when explicitly enabled"
        );
    }

    #[test]
    fn ccd_synced_to_existing_body_enable() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(10, 1);

        let body = RigidBodyBuilder::dynamic().ccd_enabled(false).build();
        world.insert_body(entity, body);

        let body = world.get_body_mut(entity).unwrap();
        body.enable_ccd(true);

        assert!(
            world.get_body(entity).unwrap().is_ccd_enabled(),
            "CCD should be enabled after sync"
        );
    }

    #[test]
    fn ccd_synced_to_existing_body_disable() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(11, 1);

        let body = RigidBodyBuilder::dynamic().ccd_enabled(true).build();
        world.insert_body(entity, body);

        let body = world.get_body_mut(entity).unwrap();
        body.enable_ccd(false);

        assert!(
            !world.get_body(entity).unwrap().is_ccd_enabled(),
            "CCD should be disabled after sync"
        );
    }

    #[test]
    fn compute_contact_material_average() {
        let a = PhysicsMaterial {
            friction: 0.4,
            restitution: 0.2,
            friction_combine: CombineMode::Average,
            restitution_combine: CombineMode::Average,
        };
        let b = PhysicsMaterial {
            friction: 0.6,
            restitution: 0.4,
            friction_combine: CombineMode::Average,
            restitution_combine: CombineMode::Average,
        };
        let (f, r) = PhysicsWorld::compute_contact_material(&a, &b);
        assert!(
            (f - 0.5).abs() < 1e-6,
            "friction average should be 0.5, got {f}"
        );
        assert!(
            (r - 0.3).abs() < 1e-6,
            "restitution average should be 0.3, got {r}"
        );
    }

    #[test]
    fn compute_contact_material_maximum_wins_over_minimum() {
        let a = PhysicsMaterial {
            friction: 0.9,
            restitution: 0.1,
            friction_combine: CombineMode::Maximum,
            restitution_combine: CombineMode::Minimum,
        };
        let b = PhysicsMaterial {
            friction: 0.3,
            restitution: 0.8,
            friction_combine: CombineMode::Minimum,
            restitution_combine: CombineMode::Maximum,
        };
        let (f, r) = PhysicsWorld::compute_contact_material(&a, &b);
        assert!(
            (f - 0.9).abs() < 1e-6,
            "Maximum mode should pick 0.9, got {f}"
        );
        assert!(
            (r - 0.8).abs() < 1e-6,
            "Maximum mode should pick 0.8, got {r}"
        );
    }

    #[test]
    fn compute_contact_material_multiply() {
        let a = PhysicsMaterial {
            friction: 0.5,
            restitution: 0.5,
            friction_combine: CombineMode::Multiply,
            restitution_combine: CombineMode::Multiply,
        };
        let b = PhysicsMaterial {
            friction: 0.4,
            restitution: 0.6,
            friction_combine: CombineMode::Multiply,
            restitution_combine: CombineMode::Multiply,
        };
        let (f, r) = PhysicsWorld::compute_contact_material(&a, &b);
        assert!(
            (f - 0.2).abs() < 1e-6,
            "Multiply mode should yield 0.2, got {f}"
        );
        assert!(
            (r - 0.3).abs() < 1e-6,
            "Multiply mode should yield 0.3, got {r}"
        );
    }

    #[test]
    fn move_position_moves_kinematic_body() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(20, 1);
        world.insert_body(entity, make_kinematic_body());

        let target = Vec3::new(5.0, 10.0, 3.0);
        world.move_position(entity, target);

        let body = world.get_body(entity).unwrap();
        let next_pos = body.next_position().translation;
        assert!(
            (next_pos.x - 5.0).abs() < 1e-5,
            "next x should be 5.0, got {}",
            next_pos.x
        );
        assert!(
            (next_pos.y - 10.0).abs() < 1e-5,
            "next y should be 10.0, got {}",
            next_pos.y
        );
        assert!(
            (next_pos.z - 3.0).abs() < 1e-5,
            "next z should be 3.0, got {}",
            next_pos.z
        );
    }

    #[test]
    fn move_position_is_noop_for_dynamic_body() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(21, 1);
        world.insert_body(entity, make_dynamic_body());

        world.move_position(entity, Vec3::new(99.0, 99.0, 99.0));

        let body = world.get_body(entity).unwrap();
        let pos = body.position().translation;
        assert!(
            (pos.x).abs() < 1e-5 && (pos.y).abs() < 1e-5 && (pos.z).abs() < 1e-5,
            "dynamic body position should be unchanged"
        );
    }

    #[test]
    fn move_rotation_rotates_kinematic_body() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(22, 1);
        world.insert_body(entity, make_kinematic_body());

        let target = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        world.move_rotation(entity, target);

        let body = world.get_body(entity).unwrap();
        let next_rot = body.next_position().rotation;
        assert!(
            (next_rot.x - target.x).abs() < 1e-5
                && (next_rot.y - target.y).abs() < 1e-5
                && (next_rot.z - target.z).abs() < 1e-5
                && (next_rot.w - target.w).abs() < 1e-5,
            "next rotation should match target"
        );
    }

    #[test]
    fn move_position_and_rotation_preserve_same_step_target() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(23, 1);
        world.insert_body(entity, make_kinematic_body());

        let target_position = Vec3::new(5.0, 10.0, 3.0);
        let target_rotation = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        world.move_position(entity, target_position);
        world.move_rotation(entity, target_rotation);

        let body = world.get_body(entity).unwrap();
        let next = body.next_position();
        assert_eq!(next.translation, target_position);
        assert!(
            (next.rotation.x - target_rotation.x).abs() < 1e-5
                && (next.rotation.y - target_rotation.y).abs() < 1e-5
                && (next.rotation.z - target_rotation.z).abs() < 1e-5
                && (next.rotation.w - target_rotation.w).abs() < 1e-5,
            "next rotation should match target"
        );
    }

    #[test]
    fn attach_child_collider_to_parent_body() {
        let mut world = PhysicsWorld::new();
        let parent_entity = Entity::new(30, 1);
        let child_entity = Entity::new(31, 1);

        let body_handle = world.insert_body(parent_entity, make_dynamic_body());
        let _ = body_handle;

        let child_collider = ColliderBuilder::ball(0.5).build();
        let result = world.attach_child_collider(child_entity, parent_entity, child_collider);

        assert!(result.is_some(), "attach should succeed when parent exists");
        assert_eq!(world.collider_count(), 1);
        assert!(world.lookup_collider(child_entity).is_some());
    }

    #[test]
    fn attach_child_collider_returns_none_for_missing_parent() {
        let mut world = PhysicsWorld::new();
        let parent_entity = Entity::new(99, 1);
        let child_entity = Entity::new(100, 1);

        let child_collider = ColliderBuilder::ball(0.5).build();
        let result = world.attach_child_collider(child_entity, parent_entity, child_collider);

        assert!(
            result.is_none(),
            "attach should fail when parent does not exist"
        );
    }

    #[test]
    fn compound_parent_and_child_both_have_colliders() {
        let mut world = PhysicsWorld::new();
        let parent_entity = Entity::new(40, 1);
        let child_entity = Entity::new(41, 1);

        let body_handle = world.insert_body(parent_entity, make_dynamic_body());
        world.insert_collider(
            parent_entity,
            ColliderBuilder::ball(1.0).build(),
            body_handle,
        );
        let child_collider = ColliderBuilder::cuboid(0.5, 0.5, 0.5).build();
        world.attach_child_collider(child_entity, parent_entity, child_collider);

        assert_eq!(
            world.collider_count(),
            2,
            "parent and child should each have a collider"
        );
    }

    #[test]
    fn compound_removing_parent_removes_all_colliders() {
        let mut world = PhysicsWorld::new();
        let parent_entity = Entity::new(50, 1);
        let child_entity = Entity::new(51, 1);

        let body_handle = world.insert_body(parent_entity, make_dynamic_body());
        world.insert_collider(
            parent_entity,
            ColliderBuilder::ball(1.0).build(),
            body_handle,
        );
        world.attach_child_collider(
            child_entity,
            parent_entity,
            ColliderBuilder::ball(0.5).build(),
        );
        assert_eq!(world.collider_count(), 2);

        world.remove_body(parent_entity);

        assert_eq!(world.body_count(), 0, "body should be removed");
        assert_eq!(
            world.collider_count(),
            0,
            "all colliders should be removed with body"
        );
        assert!(world.lookup_collider(parent_entity).is_none());
        assert!(world.lookup_collider(child_entity).is_none());
    }

    #[test]
    fn compound_removing_child_does_not_remove_parent() {
        let mut world = PhysicsWorld::new();
        let parent_entity = Entity::new(60, 1);
        let child_entity = Entity::new(61, 1);

        let body_handle = world.insert_body(parent_entity, make_dynamic_body());
        world.insert_collider(
            parent_entity,
            ColliderBuilder::ball(1.0).build(),
            body_handle,
        );
        world.attach_child_collider(
            child_entity,
            parent_entity,
            ColliderBuilder::ball(0.5).build(),
        );

        world.remove_collider(child_entity);

        assert_eq!(world.body_count(), 1, "parent body should still exist");
        assert_eq!(
            world.collider_count(),
            1,
            "only parent collider should remain"
        );
        assert!(world.lookup_body(parent_entity).is_some());
        assert!(world.lookup_collider(parent_entity).is_some());
        assert!(world.lookup_collider(child_entity).is_none());
    }

    #[test]
    fn raycast_layer_mask_blocks_hit() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(20, 1);

        let body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let body_handle = world.insert_body(entity, body);
        let groups =
            InteractionGroups::new(Group::GROUP_2, Group::GROUP_2, InteractionTestMode::And);
        let collider = ColliderBuilder::ball(1.0).collision_groups(groups).build();
        world.insert_collider(entity, collider, body_handle);

        step_world(&mut world, 1);

        let hit = world.raycast(Vec3::ZERO, Vec3::Z, 100.0, Group::GROUP_1.bits());
        assert!(
            hit.is_none(),
            "layer mask should block hit against GROUP_2 collider"
        );
    }

    #[test]
    fn raycast_layer_mask_allows_matching_hit() {
        let mut world = PhysicsWorld::new();
        let entity = Entity::new(21, 1);

        let body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let body_handle = world.insert_body(entity, body);
        let groups = InteractionGroups::new(Group::GROUP_1, Group::ALL, InteractionTestMode::And);
        let collider = ColliderBuilder::ball(1.0).collision_groups(groups).build();
        world.insert_collider(entity, collider, body_handle);

        step_world(&mut world, 1);

        let hit = world.raycast(Vec3::ZERO, Vec3::Z, 100.0, Group::GROUP_1.bits());
        assert!(hit.is_some(), "GROUP_1 mask should match GROUP_1 collider");
        assert_eq!(hit.unwrap().entity, entity);
    }

    #[test]
    fn despawn_cleans_stale_collision_pairs() {
        let (mut world, ea, _eb) = make_overlapping_world();

        step_world(&mut world, 3);
        let events = world.drain_collision_events();
        assert!(
            events.iter().any(|e| e.kind == CollisionEventKind::Enter),
            "should have an Enter event before removal"
        );

        world.remove_body(ea);

        let events = world.drain_collision_events();
        let exit_count = events
            .iter()
            .filter(|e| e.kind == CollisionEventKind::Exit)
            .count();
        assert!(
            exit_count >= 1,
            "removing a body should emit Exit events for active pairs"
        );
        assert!(
            world.active_collisions.is_empty(),
            "active_collisions should be empty after body removal"
        );
        assert_eq!(world.body_count(), 1, "only one body should remain");
    }

    #[test]
    fn despawn_cleans_stale_trigger_pairs() {
        let (mut world, ea, _eb) = make_trigger_world();

        step_world(&mut world, 3);
        let events = world.drain_trigger_events();
        assert!(
            events.iter().any(|e| e.kind == TriggerEventKind::Enter),
            "should have a trigger Enter event before removal"
        );

        world.remove_body(ea);

        let events = world.drain_trigger_events();
        let exit_count = events
            .iter()
            .filter(|e| e.kind == TriggerEventKind::Exit)
            .count();
        assert!(
            exit_count >= 1,
            "removing a body should emit trigger Exit events for active pairs"
        );
        assert!(
            world.active_triggers.is_empty(),
            "active_triggers should be empty after body removal"
        );
    }

    #[test]
    fn tracked_entities_returns_all_bodies() {
        let mut world = PhysicsWorld::new();
        let e1 = Entity::new(1, 1);
        let e2 = Entity::new(2, 1);
        world.insert_body(e1, make_dynamic_body());
        world.insert_body(e2, make_static_body());

        let tracked = world.tracked_entities();
        assert_eq!(tracked.len(), 2);
        assert!(tracked.contains(&e1));
        assert!(tracked.contains(&e2));
    }

    #[test]
    fn cleanup_dead_reuses_live_and_tracked_scratch_sets() {
        let mut world = PhysicsWorld::new();
        let mut alive = Vec::new();
        for index in 0..32 {
            let entity = Entity::new(index, 1);
            world.insert_body(entity, make_dynamic_body());
            alive.push(entity);
        }

        world.cleanup_dead_with_alive(alive.iter().copied());
        let live_capacity = world.cleanup_live_entities.capacity();
        let tracked_capacity = world.cleanup_tracked_entities.capacity();
        assert!(live_capacity >= 32);
        assert!(tracked_capacity >= 32);
        assert!(world.cleanup_live_entities.is_empty());
        assert!(world.cleanup_tracked_entities.is_empty());

        world.cleanup_dead_with_alive(alive.iter().copied());
        assert_eq!(world.cleanup_live_entities.capacity(), live_capacity);
        assert_eq!(world.cleanup_tracked_entities.capacity(), tracked_capacity);
        assert!(world.cleanup_live_entities.is_empty());
        assert!(world.cleanup_tracked_entities.is_empty());

        world.cleanup_dead_with_alive(alive.iter().copied().take(16));
        assert_eq!(world.body_count(), 16);
        assert_eq!(world.cleanup_live_entities.capacity(), live_capacity);
        assert_eq!(world.cleanup_tracked_entities.capacity(), tracked_capacity);
        assert!(world.cleanup_live_entities.is_empty());
        assert!(world.cleanup_tracked_entities.is_empty());
    }
}
