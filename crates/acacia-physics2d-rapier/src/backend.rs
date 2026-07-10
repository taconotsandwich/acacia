//! The rapier2d-backed implementation of [`PhysicsBackend2D`].
//!
//! `RapierBackend2D` owns one rapier2d simulation context plus the ECS-Entity ↔
//! rapier-handle maps. The engine-facing `PhysicsWorld2D` facade (in
//! `acacia-physics2d`) drives it through the object-safe [`PhysicsBackend2D`]
//! trait; the facade owns per-world `gravity` and the pending joint-break events
//! and passes gravity into [`RapierBackend2D::step_simulation`] each tick.

use std::any::Any;

use acacia_core::Entity;
use glam::Vec2;
use hashbrown::{HashMap, HashSet};
use rapier2d::dynamics::CoefficientCombineRule;
use rapier2d::parry::query::ShapeCastOptions;
use rapier2d::prelude::*;
use smallvec::SmallVec;

use acacia_physics2d::backend::PhysicsBackend2D;
use acacia_physics2d::components::{
    BodyType, Collider2D, ColliderProps2D, CombineMode2D, Joint2D, JointType2D, Rigidbody2D,
};
use acacia_physics2d::events::{
    CollisionEvent2D, CollisionEventKind2D, ContactPoint2D, TriggerEvent2D, TriggerEventKind2D,
};
use acacia_physics2d::layers::{CollisionMatrix2D, Layers2D};
use acacia_physics2d::queries::{
    OverlapHit2D, PhysicsHit2D, PhysicsQuery2D, QueryShape2D, QueryTriggerMode2D,
};
use acacia_physics2d::resources::force_buffer::ForceEntry2D;

use crate::conversions::{
    pos_angle_from_pose, pose_from_pos_angle, vec2_from_rapier, vec2_to_rapier,
};

#[inline]
fn entity_to_u64(e: Entity) -> u64 {
    (e.generation() as u64) << 32 | e.index() as u64
}

#[inline]
fn entity_from_u64(v: u64) -> Entity {
    Entity::new(v as u32, (v >> 32) as u32)
}

/// Combine two depenetration components on a single axis: keep whichever pushes
/// further from zero. 2D mirror of the 3D helper of the same name.
#[inline]
fn max_toward(a: f32, b: f32) -> f32 {
    if a.abs() >= b.abs() {
        a
    } else {
        b
    }
}

/// One rapier2d simulation context plus ECS-Entity ↔ rapier-handle maps. The
/// concrete backend behind a [`acacia_physics2d::PhysicsWorld2D`]; gravity and
/// pending joint-break events live on the facade, not here.
pub struct RapierBackend2D {
    pub(crate) pipeline: PhysicsPipeline,
    pub(crate) rigid_body_set: RigidBodySet,
    pub(crate) collider_set: ColliderSet,
    pub(crate) impulse_joint_set: ImpulseJointSet,
    pub(crate) multibody_joint_set: MultibodyJointSet,
    pub(crate) island_manager: IslandManager,
    pub(crate) broad_phase: BroadPhaseBvh,
    pub(crate) narrow_phase: NarrowPhase,
    pub(crate) ccd_solver: CCDSolver,
    pub(crate) integration_parameters: IntegrationParameters,

    pub(crate) entity_to_body: HashMap<Entity, RigidBodyHandle>,
    pub(crate) body_to_entity: HashMap<RigidBodyHandle, Entity>,
    pub(crate) entity_to_collider: HashMap<Entity, ColliderHandle>,
    pub(crate) collider_to_entity: HashMap<ColliderHandle, Entity>,
    /// ECS entity → rapier impulse-joint handle. The joint entity is distinct
    /// from `body_a` / `body_b`; it owns the `Joint2D` component.
    pub(crate) entity_to_joint: HashMap<Entity, ImpulseJointHandle>,

    /// Currently active contact pairs (sorted by raw entity id). Maintained
    /// across ticks so `collect_events` can derive Enter / Stay / Exit by
    /// diffing against the current step's contact set.
    pub(crate) active_collisions: HashSet<[u64; 2]>,
    /// Currently active trigger (sensor) overlaps. Same convention.
    pub(crate) active_triggers: HashSet<[u64; 2]>,
    event_collision_pairs_scratch: HashSet<[u64; 2]>,
    event_trigger_pairs_scratch: HashSet<[u64; 2]>,
    /// Filled by `collect_events` at the end of each step, drained by the
    /// publish system (through the facade). `pub` so white-box tests can seed
    /// events via the downcast handle.
    pub pending_collision_events: Vec<CollisionEvent2D>,
    pub pending_trigger_events: Vec<TriggerEvent2D>,
    cleanup_tracked_entities: Vec<Entity>,
}

impl RapierBackend2D {
    pub fn new() -> Self {
        Self {
            pipeline: PhysicsPipeline::new(),
            rigid_body_set: RigidBodySet::new(),
            collider_set: ColliderSet::new(),
            impulse_joint_set: ImpulseJointSet::new(),
            multibody_joint_set: MultibodyJointSet::new(),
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
            event_collision_pairs_scratch: HashSet::new(),
            event_trigger_pairs_scratch: HashSet::new(),
            pending_collision_events: Vec::new(),
            pending_trigger_events: Vec::new(),
            cleanup_tracked_entities: Vec::new(),
        }
    }

    pub fn lookup_body(&self, entity: Entity) -> Option<RigidBodyHandle> {
        self.entity_to_body.get(&entity).copied()
    }

    pub fn lookup_collider(&self, entity: Entity) -> Option<ColliderHandle> {
        self.entity_to_collider.get(&entity).copied()
    }

    /// Borrow the live rapier `RigidBody` for an entity, if it has one.
    pub fn get_body(&self, entity: Entity) -> Option<&RigidBody> {
        let handle = self.lookup_body(entity)?;
        self.rigid_body_set.get(handle)
    }

    /// Borrow the live rapier `Collider` for an entity, if it has one.
    /// Useful for external observers (tests, debug overlays) that need to
    /// read the world-space position of a parented collider.
    pub fn get_collider(&self, entity: Entity) -> Option<&Collider> {
        let handle = self.lookup_collider(entity)?;
        self.collider_set.get(handle)
    }

    /// Mutably borrow the live rapier `RigidBody` for an entity, if it has one.
    pub fn get_body_mut(&mut self, entity: Entity) -> Option<&mut RigidBody> {
        let handle = self.lookup_body(entity)?;
        self.rigid_body_set.get_mut(handle)
    }

    /// Look up the rapier joint handle for a `Joint2D`-bearing entity.
    pub fn lookup_joint(&self, entity: Entity) -> Option<ImpulseJointHandle> {
        self.entity_to_joint.get(&entity).copied()
    }

    /// Insert a rapier impulse joint and record the entity ↔ handle mapping.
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

    /// Remove just a collider (not its parent body).
    pub fn remove_collider(&mut self, entity: Entity) {
        if let Some(ch) = self.entity_to_collider.remove(&entity) {
            self.collider_set
                .remove(ch, &mut self.island_manager, &mut self.rigid_body_set, true);
            self.collider_to_entity.remove(&ch);
        }
    }

    /// Return every entity currently tracked as a child collider in this
    /// world (i.e., has a `ColliderHandle` but no `RigidBodyHandle`).
    pub fn tracked_child_collider_entities(&self) -> Vec<Entity> {
        self.entity_to_collider
            .keys()
            .copied()
            .filter(|e| !self.entity_to_body.contains_key(e))
            .collect()
    }

    /// One rapier step at the supplied dt under `gravity`, then
    /// `collect_events`. Pure rapier on the step itself; `collect_events` reads
    /// back from the NarrowPhase and walks `active_collisions` /
    /// `active_triggers` to derive Enter / Stay / Exit events.
    pub fn step_simulation(&mut self, dt: f32, gravity: Vec2) {
        self.integration_parameters.dt = dt;
        self.pipeline.step(
            vec2_to_rapier(gravity),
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

    /// Canonical pair key (smaller raw value first) so `(a, b)` and `(b, a)`
    /// hash to the same slot.
    fn pair_key(a: Entity, b: Entity) -> [u64; 2] {
        let ra = entity_to_u64(a);
        let rb = entity_to_u64(b);
        if ra <= rb {
            [ra, rb]
        } else {
            [rb, ra]
        }
    }

    /// Read the NarrowPhase and populate `pending_*_events` with Enter / Stay
    /// / Exit. Direct port of `crates/acacia-physics/src/resources/world.rs:
    /// 375-490` with 2D types.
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
                CollisionEventKind2D::Stay
            } else {
                CollisionEventKind2D::Enter
            };

            let mut contact_points: SmallVec<[ContactPoint2D; 4]> = SmallVec::new();
            let mut total_normal_impulse = 0.0_f32;
            let mut total_tangent_impulse = 0.0_f32;

            for manifold in &pair.manifolds {
                let normal = vec2_from_rapier(manifold.data.normal);
                for sc in &manifold.data.solver_contacts {
                    contact_points.push(ContactPoint2D {
                        position: vec2_from_rapier(sc.point),
                        normal,
                        penetration: -sc.dist,
                        impulse: sc.warmstart_impulse,
                    });
                    total_normal_impulse += sc.warmstart_impulse;
                    total_tangent_impulse += sc.warmstart_tangent_impulse[0];
                }
            }

            // Canonicalize entity ordering for the emitted event so consumers
            // can dedupe with `min/max` semantics.
            let (ea, eb) = if entity_to_u64(entity_a) <= entity_to_u64(entity_b) {
                (entity_a, entity_b)
            } else {
                (entity_b, entity_a)
            };

            self.pending_collision_events.push(CollisionEvent2D {
                entity_a: ea,
                entity_b: eb,
                kind,
                contact_points,
                total_normal_impulse,
                total_tangent_impulse,
            });
        }

        for &key in &self.active_collisions {
            if !self.event_collision_pairs_scratch.contains(&key) {
                self.pending_collision_events.push(CollisionEvent2D {
                    entity_a: entity_from_u64(key[0]),
                    entity_b: entity_from_u64(key[1]),
                    kind: CollisionEventKind2D::Exit,
                    contact_points: SmallVec::new(),
                    total_normal_impulse: 0.0,
                    total_tangent_impulse: 0.0,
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
                TriggerEventKind2D::Stay
            } else {
                TriggerEventKind2D::Enter
            };
            let (ea, eb) = if entity_to_u64(entity_a) <= entity_to_u64(entity_b) {
                (entity_a, entity_b)
            } else {
                (entity_b, entity_a)
            };
            self.pending_trigger_events.push(TriggerEvent2D {
                entity_a: ea,
                entity_b: eb,
                kind,
            });
        }

        for &key in &self.active_triggers {
            if !self.event_trigger_pairs_scratch.contains(&key) {
                self.pending_trigger_events.push(TriggerEvent2D {
                    entity_a: entity_from_u64(key[0]),
                    entity_b: entity_from_u64(key[1]),
                    kind: TriggerEventKind2D::Exit,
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

    /// Resolve `PhysicsQuery2D` (Acacia-side) to a rapier `QueryFilter`.
    ///
    /// Layer mask semantics: `query.layers` is a STRICT filter — the query
    /// only sees colliders whose `Layers2D.bits` overlap with the mask. We
    /// achieve this by setting the query's `filter` to the layer mask (so
    /// the rapier `And` test `(box.membership & query.filter) != 0` rejects
    /// colliders on excluded layers).
    fn build_query_filter(&self, query: PhysicsQuery2D) -> QueryFilter<'_> {
        let mut filter = QueryFilter::default().groups(InteractionGroups::new(
            Group::ALL,
            Group::from_bits_retain(query.layers.unwrap_or(u32::MAX)),
            InteractionTestMode::And,
        ));
        if let Some(ignore) = query.ignore {
            if let Some(ch) = self.lookup_collider(ignore) {
                filter = filter.exclude_collider(ch);
            }
            if let Some(bh) = self.lookup_body(ignore) {
                filter = filter.exclude_rigid_body(bh);
            }
        }
        // UseGlobal currently resolves to Collide (Unity 2D default).
        match query.trigger_mode {
            QueryTriggerMode2D::Ignore => filter = filter.exclude_sensors(),
            QueryTriggerMode2D::Collide | QueryTriggerMode2D::UseGlobal => {}
        }
        filter
    }
}

impl Default for RapierBackend2D {
    fn default() -> Self {
        Self::new()
    }
}

impl PhysicsBackend2D for RapierBackend2D {
    fn sync_entity(
        &mut self,
        entity: Entity,
        rb: &Rigidbody2D,
        global_pos: Vec2,
        global_rot: f32,
        collider: Option<&Collider2D>,
        props: Option<&ColliderProps2D>,
        layers: Option<&Layers2D>,
        matrix: Option<&CollisionMatrix2D>,
    ) {
        let pose = pose_from_pos_angle(global_pos, global_rot);

        if let Some(body_handle) = self.lookup_body(entity) {
            if let Some(body) = self.rigid_body_set.get_mut(body_handle) {
                body.set_position(pose, true);
                body.set_body_type(body_type_to_rapier(rb.body_type), true);
                body.set_gravity_scale(rb.gravity_scale, true);
                body.set_linear_damping(rb.linear_damping);
                body.set_angular_damping(rb.angular_damping);
                // 2D: X and Y rotations are not physically meaningful; always
                // lock them and toggle Z based on user's freeze flag.
                body.set_enabled_rotations(false, false, !rb.freeze_rotation, true);
                body.set_enabled_translations(!rb.freeze_position.x, !rb.freeze_position.y, true);
                body.enable_ccd(rb.ccd_enabled);
            }
            // Update existing collider's collision_groups in place.
            if let Some(ch) = self.lookup_collider(entity) {
                if let Some(col) = self.collider_set.get_mut(ch) {
                    col.set_collision_groups(compute_interaction_groups(layers, matrix));
                }
            }
            apply_mass_override(rb.mass_override, body_handle, self);
        } else {
            let rapier_body = build_rapier_body(rb, pose);
            let body_handle = self.rigid_body_set.insert(rapier_body);
            self.entity_to_body.insert(entity, body_handle);
            self.body_to_entity.insert(body_handle, entity);

            if let Some(shape) = collider {
                if let Some(rapier_col) = build_rapier_collider(shape, props, layers, matrix) {
                    let ch = self.collider_set.insert_with_parent(
                        rapier_col,
                        body_handle,
                        &mut self.rigid_body_set,
                    );
                    self.entity_to_collider.insert(entity, ch);
                    self.collider_to_entity.insert(ch, entity);
                }
            }
            apply_mass_override(rb.mass_override, body_handle, self);
        }
    }

    fn rebuild_collider(
        &mut self,
        entity: Entity,
        collider: &Collider2D,
        props: Option<&ColliderProps2D>,
        layers: Option<&Layers2D>,
        matrix: Option<&CollisionMatrix2D>,
    ) {
        let body_handle = match self.lookup_body(entity) {
            Some(h) => h,
            None => return,
        };
        self.remove_collider(entity);
        if let Some(rapier_col) = build_rapier_collider(collider, props, layers, matrix) {
            let ch = self.collider_set.insert_with_parent(
                rapier_col,
                body_handle,
                &mut self.rigid_body_set,
            );
            self.entity_to_collider.insert(entity, ch);
            self.collider_to_entity.insert(ch, entity);
        }
    }

    fn sync_child_collider(
        &mut self,
        child_entity: Entity,
        parent_entity: Entity,
        collider: &Collider2D,
        props: Option<&ColliderProps2D>,
        layers: Option<&Layers2D>,
        local_pos: Vec2,
        local_rot: f32,
        matrix: Option<&CollisionMatrix2D>,
    ) {
        let Some(body_handle) = self.lookup_body(parent_entity) else {
            return;
        };

        if let Some(ch) = self.lookup_collider(child_entity) {
            // Re-sync the live, cheap fields. Shape stays put.
            if let Some(col) = self.collider_set.get_mut(ch) {
                let base_offset = props.map(|p| p.offset).unwrap_or(Vec2::ZERO);
                col.set_position_wrt_parent(pose_from_pos_angle(
                    base_offset + local_pos,
                    local_rot,
                ));
                col.set_collision_groups(compute_interaction_groups(layers, matrix));
                if let Some(props) = props {
                    col.set_sensor(props.is_trigger);
                    col.set_friction(props.material.friction);
                    col.set_restitution(props.material.restitution);
                }
            }
            return;
        }

        let Some(mut rapier_col) = build_rapier_collider(collider, props, layers, matrix) else {
            return;
        };
        // Compose the child's LocalTransform2D with the props.offset so the
        // collider lives in the body's local frame at the requested pose.
        let base_offset = props.map(|p| p.offset).unwrap_or(Vec2::ZERO);
        rapier_col.set_position_wrt_parent(pose_from_pos_angle(base_offset + local_pos, local_rot));

        let ch =
            self.collider_set
                .insert_with_parent(rapier_col, body_handle, &mut self.rigid_body_set);
        self.entity_to_collider.insert(child_entity, ch);
        self.collider_to_entity.insert(ch, child_entity);
    }

    fn remove_body(&mut self, entity: Entity) {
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
            let pending_collisions = &mut self.pending_collision_events;
            self.active_collisions.retain(|key| {
                if key[0] == entity_bits || key[1] == entity_bits {
                    pending_collisions.push(CollisionEvent2D {
                        entity_a: entity_from_u64(key[0]),
                        entity_b: entity_from_u64(key[1]),
                        kind: CollisionEventKind2D::Exit,
                        contact_points: SmallVec::new(),
                        total_normal_impulse: 0.0,
                        total_tangent_impulse: 0.0,
                    });
                    false
                } else {
                    true
                }
            });
            let pending_triggers = &mut self.pending_trigger_events;
            self.active_triggers.retain(|key| {
                if key[0] == entity_bits || key[1] == entity_bits {
                    pending_triggers.push(TriggerEvent2D {
                        entity_a: entity_from_u64(key[0]),
                        entity_b: entity_from_u64(key[1]),
                        kind: TriggerEventKind2D::Exit,
                    });
                    false
                } else {
                    true
                }
            });
        }
    }

    fn cleanup_dead(&mut self, alive: &HashSet<Entity>) {
        self.cleanup_tracked_entities.clear();
        self.cleanup_tracked_entities
            .extend(self.entity_to_body.keys().copied());
        while let Some(e) = self.cleanup_tracked_entities.pop() {
            if !alive.contains(&e) {
                self.remove_body(e);
            }
        }
        self.cleanup_tracked_entities.clear();
        self.cleanup_tracked_entities
            .extend(self.entity_to_collider.keys().copied());
        while let Some(e) = self.cleanup_tracked_entities.pop() {
            if !alive.contains(&e) {
                self.remove_collider(e);
            }
        }
        // Drop joint entries whose owning ECS entity no longer exists.
        self.cleanup_tracked_entities.clear();
        self.cleanup_tracked_entities
            .extend(self.entity_to_joint.keys().copied());
        while let Some(e) = self.cleanup_tracked_entities.pop() {
            if !alive.contains(&e) {
                self.remove_joint(e);
            }
        }
        // Drop any joint mapping whose rapier handle was transitively removed
        // when one of its bodies was despawned.
        self.entity_to_joint
            .retain(|_, handle| self.impulse_joint_set.get(*handle).is_some());
    }

    fn has_body(&self, entity: Entity) -> bool {
        self.entity_to_body.contains_key(&entity)
    }

    fn has_collider(&self, entity: Entity) -> bool {
        self.entity_to_collider.contains_key(&entity)
    }

    fn has_joint(&self, entity: Entity) -> bool {
        self.entity_to_joint.contains_key(&entity)
    }

    fn body_count(&self) -> usize {
        self.entity_to_body.len()
    }

    fn collider_count(&self) -> usize {
        self.entity_to_collider.len()
    }

    fn joint_count(&self) -> usize {
        self.entity_to_joint.len()
    }

    fn linear_velocity(&self, entity: Entity) -> Option<Vec2> {
        self.get_body(entity).map(|b| vec2_from_rapier(b.linvel()))
    }

    fn angular_velocity(&self, entity: Entity) -> Option<f32> {
        self.get_body(entity).map(|b| b.angvel())
    }

    fn set_linear_velocity(&mut self, entity: Entity, velocity: Vec2) {
        if let Some(body) = self.get_body_mut(entity) {
            body.set_linvel(vec2_to_rapier(velocity), true);
        }
    }

    fn set_angular_velocity(&mut self, entity: Entity, velocity: f32) {
        if let Some(body) = self.get_body_mut(entity) {
            body.set_angvel(velocity, true);
        }
    }

    fn wake_up(&mut self, entity: Entity) {
        if let Some(body) = self.get_body_mut(entity) {
            body.wake_up(true);
        }
    }

    fn tracked_entities(&self) -> Vec<Entity> {
        self.entity_to_body.keys().copied().collect()
    }

    fn apply_force_entry(&mut self, entry: &ForceEntry2D) {
        let entity = entry.entity();
        let Some(body_handle) = self.lookup_body(entity) else {
            return;
        };
        let Some(body) = self.rigid_body_set.get_mut(body_handle) else {
            return;
        };
        match entry {
            ForceEntry2D::Force { force, .. } => body.add_force(vec2_to_rapier(*force), true),
            ForceEntry2D::Impulse { impulse, .. } => {
                body.apply_impulse(vec2_to_rapier(*impulse), true)
            }
            ForceEntry2D::Torque { torque, .. } => body.add_torque(*torque, true),
            ForceEntry2D::TorqueImpulse { impulse, .. } => {
                body.apply_torque_impulse(*impulse, true)
            }
            ForceEntry2D::ForceAtPoint { force, point, .. } => {
                body.add_force_at_point(vec2_to_rapier(*force), vec2_to_rapier(*point), true)
            }
            ForceEntry2D::ImpulseAtPoint { impulse, point, .. } => {
                body.apply_impulse_at_point(vec2_to_rapier(*impulse), vec2_to_rapier(*point), true)
            }
        }
    }

    fn step(&mut self, dt: f32, gravity: Vec2) {
        self.step_simulation(dt, gravity);
    }

    fn sync_joint(
        &mut self,
        joint_entity: Entity,
        body_a: Entity,
        body_b: Entity,
        joint: &Joint2D,
    ) {
        if self.has_joint(joint_entity) {
            return;
        }
        let body_a_handle = match self.lookup_body(body_a) {
            Some(h) => h,
            None => return, // body not yet inserted in rapier this tick
        };
        let body_b_handle = match self.lookup_body(body_b) {
            Some(h) => h,
            None => return,
        };
        let mut rapier_joint = build_rapier_joint_2d(joint);
        rapier_joint.contacts_enabled = joint.enable_collision;
        self.insert_joint(joint_entity, body_a_handle, body_b_handle, rapier_joint);
    }

    fn joint_break_magnitudes(&self, joint_entity: Entity, inv_dt: f32) -> Option<(f32, f32)> {
        let handle = self.lookup_joint(joint_entity)?;
        let impulse_joint = self.impulse_joint_set.get(handle)?;
        // 2D `SpatialVector` is `Vec3` = [lin_x, lin_y, ang_z].
        let impulses = impulse_joint.impulses;
        let force_mag = Vec2::new(impulses.x, impulses.y).length() * inv_dt;
        let torque_mag = impulses.z.abs() * inv_dt;
        Some((force_mag, torque_mag))
    }

    fn remove_joint(&mut self, entity: Entity) {
        if let Some(handle) = self.entity_to_joint.remove(&entity) {
            self.impulse_joint_set.remove(handle, true);
        }
    }

    fn body_pose(&self, entity: Entity) -> Option<(Vec2, f32)> {
        let body = self.get_body(entity)?;
        Some(pos_angle_from_pose(body.position()))
    }

    fn drain_collision_events(&mut self) -> Vec<CollisionEvent2D> {
        let mut drained = Vec::with_capacity(self.pending_collision_events.len());
        drained.extend(self.pending_collision_events.drain(..));
        drained
    }

    fn drain_collision_events_iter(&mut self) -> std::vec::Drain<'_, CollisionEvent2D> {
        self.pending_collision_events.drain(..)
    }

    fn collision_events(&self) -> &[CollisionEvent2D] {
        &self.pending_collision_events
    }

    fn drain_trigger_events(&mut self) -> Vec<TriggerEvent2D> {
        let mut drained = Vec::with_capacity(self.pending_trigger_events.len());
        drained.extend(self.pending_trigger_events.drain(..));
        drained
    }

    fn drain_trigger_events_iter(&mut self) -> std::vec::Drain<'_, TriggerEvent2D> {
        self.pending_trigger_events.drain(..)
    }

    fn trigger_events(&self) -> &[TriggerEvent2D] {
        &self.pending_trigger_events
    }

    fn raycast(
        &self,
        origin: Vec2,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQuery2D,
    ) -> Option<PhysicsHit2D> {
        let filter = self.build_query_filter(query);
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
        let filter = self.build_query_filter(query);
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
        let filter = self.build_query_filter(query);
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

        let filter = self.build_query_filter(query);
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
        let filter = self.build_query_filter(query);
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
        let filter = self.build_query_filter(query);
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
        let filter = self.build_query_filter(query);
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
}

// -------------------------------------------------------------------------
// Helpers (private to the crate)
// -------------------------------------------------------------------------

/// Map a `CombineMode2D` to the rapier-native `CoefficientCombineRule`. Free
/// function rather than a `From` impl because the orphan rule forbids
/// implementing a foreign trait for a foreign type from this crate.
pub(crate) fn combine_rule_2d(mode: CombineMode2D) -> CoefficientCombineRule {
    match mode {
        CombineMode2D::Average => CoefficientCombineRule::Average,
        CombineMode2D::Minimum => CoefficientCombineRule::Min,
        CombineMode2D::Maximum => CoefficientCombineRule::Max,
        CombineMode2D::Multiply => CoefficientCombineRule::Multiply,
    }
}

fn body_type_to_rapier(bt: BodyType) -> RigidBodyType {
    match bt {
        BodyType::Dynamic => RigidBodyType::Dynamic,
        BodyType::Kinematic => RigidBodyType::KinematicPositionBased,
        BodyType::Static => RigidBodyType::Fixed,
    }
}

fn build_rapier_body(rb: &Rigidbody2D, pose: rapier2d::math::Pose) -> RigidBody {
    let mut builder = match rb.body_type {
        BodyType::Dynamic => RigidBodyBuilder::dynamic(),
        BodyType::Kinematic => RigidBodyBuilder::kinematic_position_based(),
        BodyType::Static => RigidBodyBuilder::fixed(),
    };

    builder = builder
        .pose(pose)
        .gravity_scale(rb.gravity_scale)
        .linear_damping(rb.linear_damping)
        .angular_damping(rb.angular_damping)
        .enabled_translations(!rb.freeze_position.x, !rb.freeze_position.y)
        .ccd_enabled(rb.ccd_enabled);

    if rb.freeze_rotation {
        builder = builder.lock_rotations();
    }

    builder.build()
}

fn build_rapier_collider(
    collider: &Collider2D,
    props: Option<&ColliderProps2D>,
    layers: Option<&Layers2D>,
    matrix: Option<&CollisionMatrix2D>,
) -> Option<Collider> {
    // For Capsule, the local axis is Y (`capsule_y`), matching the
    // `Collider2D::Capsule` doc-comment and the 3D analogue's vertical-axis
    // convention. Polygon expects a convex CCW vertex list — non-convex
    // input causes `convex_polyline` to return `None`, in which case we
    // warn and skip insertion (the rigid body still lives, just without a
    // collider on this entity).
    let mut builder = match collider {
        Collider2D::Circle { radius } => ColliderBuilder::ball(*radius),
        Collider2D::Box { half_extents } => ColliderBuilder::cuboid(half_extents.x, half_extents.y),
        Collider2D::Capsule {
            half_height,
            radius,
        } => ColliderBuilder::capsule_y(*half_height, *radius),
        Collider2D::Polygon { vertices } => {
            let points: Vec<_> = vertices.iter().map(|v| vec2_to_rapier(*v)).collect();
            match ColliderBuilder::convex_polyline(points) {
                Some(b) => b,
                None => {
                    tracing::warn!(
                        "Collider2D::Polygon rejected by rapier (non-convex or fewer than 3 vertices), skipping collider"
                    );
                    return None;
                }
            }
        }
        Collider2D::Edge { a, b } => {
            ColliderBuilder::segment(vec2_to_rapier(*a), vec2_to_rapier(*b))
        }
    };

    if let Some(props) = props {
        builder = builder
            .sensor(props.is_trigger)
            .density(props.density)
            .contact_skin(props.contact_skin)
            .translation(vec2_to_rapier(props.offset))
            .friction(props.material.friction)
            .restitution(props.material.restitution)
            // Honor PhysicsMaterial2D combine modes via rapier-native semantics.
            // (3D still uses rapier default Average; will converge later.)
            .friction_combine_rule(combine_rule_2d(props.material.friction_combine))
            .restitution_combine_rule(combine_rule_2d(props.material.restitution_combine));
    }

    builder = builder.collision_groups(compute_interaction_groups(layers, matrix));
    Some(builder.build())
}

/// Compute rapier `InteractionGroups` from an entity's `Layers2D` and the
/// world-level `CollisionMatrix2D`. When either is absent, every collider
/// belongs to `Group::ALL` with `Group::ALL` filter — i.e. collide-with-all.
pub(crate) fn compute_interaction_groups(
    layers: Option<&Layers2D>,
    matrix: Option<&CollisionMatrix2D>,
) -> InteractionGroups {
    match (layers, matrix) {
        (Some(layers), Some(matrix)) => InteractionGroups::new(
            Group::from_bits_retain(layers.bits),
            Group::from_bits_retain(matrix.compute_filter_mask(layers.bits)),
            InteractionTestMode::And,
        ),
        _ => InteractionGroups::new(Group::ALL, Group::ALL, InteractionTestMode::And),
    }
}

/// Zero collider densities, recompute mass props, then set additional mass to
/// the user-specified override.
fn apply_mass_override(
    mass_override: Option<f32>,
    body_handle: RigidBodyHandle,
    pw: &mut RapierBackend2D,
) {
    let Some(desired) = mass_override else {
        return;
    };
    let collider_handles: Vec<ColliderHandle> = pw
        .rigid_body_set
        .get(body_handle)
        .map(|b| b.colliders().to_vec())
        .unwrap_or_default();
    for ch in &collider_handles {
        if let Some(col) = pw.collider_set.get_mut(*ch) {
            col.set_density(0.0);
        }
    }
    if let Some(body) = pw.rigid_body_set.get_mut(body_handle) {
        body.recompute_mass_properties_from_colliders(&pw.collider_set);
        body.set_additional_mass(desired.max(0.0), false);
    }
}

/// Translate a `Joint2D` into a rapier `GenericJoint`. Maps:
/// - `Fixed` → `FixedJoint`
/// - `Revolute` → `RevoluteJoint` (Z-axis hinge, no axis parameter in 2D)
/// - `Prismatic` → `PrismaticJoint` with the configured local axis
/// - `Distance` → `RopeJoint` (max-distance constraint)
/// - `Spring` → `SpringJoint`
pub(crate) fn build_rapier_joint_2d(joint: &Joint2D) -> GenericJoint {
    let anchor_a = vec2_to_rapier(joint.anchor_a);
    let anchor_b = vec2_to_rapier(joint.anchor_b);

    match &joint.joint_type {
        JointType2D::Fixed => {
            let mut j = FixedJoint::new();
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            j.data
        }
        JointType2D::Revolute { limits, motor } => {
            let mut j = RevoluteJoint::new();
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            if let Some((min, max)) = limits {
                j.set_limits([*min, *max]);
            }
            if let Some(m) = motor {
                j.set_motor(m.target_position, m.target_velocity, m.stiffness, m.damping);
                j.set_motor_max_force(m.max_force);
            }
            j.data
        }
        JointType2D::Prismatic {
            axis,
            limits,
            motor,
        } => {
            let mut j = PrismaticJoint::new(vec2_to_rapier(*axis));
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            if let Some((min, max)) = limits {
                j.set_limits([*min, *max]);
            }
            if let Some(m) = motor {
                j.set_motor(m.target_position, m.target_velocity, m.stiffness, m.damping);
                j.set_motor_max_force(m.max_force);
            }
            j.data
        }
        JointType2D::Distance { max_distance } => {
            let mut j = RopeJoint::new(*max_distance);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            j.data
        }
        JointType2D::Spring {
            rest_length,
            stiffness,
            damping,
        } => {
            let mut j = SpringJoint::new(*rest_length, *stiffness, *damping);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            j.data
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::Entity;
    use acacia_physics2d::events::JointBreakEvent2D;
    use acacia_physics2d::{PhysicsWorld2D, PhysicsWorlds2D, World2DId};
    use std::sync::Arc;

    #[test]
    fn world_starts_empty() {
        let w = RapierBackend2D::new();
        assert_eq!(w.body_count(), 0);
        assert_eq!(w.collider_count(), 0);
    }

    #[test]
    fn registry_lazy_creation() {
        let mut reg = PhysicsWorlds2D::from_backend_factory(
            Arc::new(|_gravity: Vec2| -> Box<dyn PhysicsBackend2D> {
                Box::new(RapierBackend2D::new())
            }),
            Vec2::new(0.0, -9.81),
        );
        assert!(!reg.contains(World2DId(0)));
        let _ = reg.get_or_default(World2DId(0));
        assert!(reg.contains(World2DId(0)));
        assert!(!reg.contains(World2DId(7)));
    }

    #[test]
    fn registry_default_gravity_propagates() {
        let mut reg = PhysicsWorlds2D::from_backend_factory(
            Arc::new(|_gravity: Vec2| -> Box<dyn PhysicsBackend2D> {
                Box::new(RapierBackend2D::new())
            }),
            Vec2::new(0.0, -20.0),
        );
        let w = reg.get_or_default(World2DId(3));
        assert_eq!(w.gravity, Vec2::new(0.0, -20.0));
    }

    #[test]
    fn sync_inserts_body() {
        let mut w = RapierBackend2D::new();
        let e = Entity::new(1, 1);
        let rb = Rigidbody2D::default();
        w.sync_entity(e, &rb, Vec2::new(0.0, 5.0), 0.0, None, None, None, None);
        assert_eq!(w.body_count(), 1);
        assert!(w.lookup_body(e).is_some());
    }

    #[test]
    fn sync_inserts_collider() {
        let mut w = RapierBackend2D::new();
        let e = Entity::new(1, 1);
        let rb = Rigidbody2D::default();
        let c = Collider2D::circle(0.5);
        w.sync_entity(e, &rb, Vec2::ZERO, 0.0, Some(&c), None, None, None);
        assert_eq!(w.body_count(), 1);
        assert_eq!(w.collider_count(), 1);
    }

    #[test]
    fn rebuild_collider_changes_shape() {
        let mut w = RapierBackend2D::new();
        let e = Entity::new(1, 1);
        let rb = Rigidbody2D::default();
        let c = Collider2D::rect(Vec2::ONE);
        w.sync_entity(e, &rb, Vec2::ZERO, 0.0, Some(&c), None, None, None);

        w.rebuild_collider(e, &Collider2D::circle(2.0), None, None, None);
        let ch = w.lookup_collider(e).unwrap();
        let col = w.collider_set.get(ch).unwrap();
        let ball = col.shape().as_ball().unwrap();
        assert!((ball.radius - 2.0).abs() < 1e-5);
    }

    #[test]
    fn cleanup_removes_dead_body() {
        let mut w = RapierBackend2D::new();
        let alive = Entity::new(1, 1);
        let dead = Entity::new(2, 1);
        let rb = Rigidbody2D::default();
        w.sync_entity(alive, &rb, Vec2::ZERO, 0.0, None, None, None, None);
        w.sync_entity(dead, &rb, Vec2::ZERO, 0.0, None, None, None, None);
        assert_eq!(w.body_count(), 2);

        let mut alive_set: HashSet<Entity> = HashSet::new();
        alive_set.insert(alive);
        w.cleanup_dead(&alive_set);
        assert_eq!(w.body_count(), 1);
        assert!(w.lookup_body(alive).is_some());
        assert!(w.lookup_body(dead).is_none());
    }

    #[test]
    fn cleanup_dead_reuses_tracked_entity_scratch() {
        let mut w = RapierBackend2D::new();
        let rb = Rigidbody2D::default();
        let mut alive_set: HashSet<Entity> = HashSet::new();
        for index in 0..32 {
            let entity = Entity::new(index, 1);
            w.sync_entity(entity, &rb, Vec2::ZERO, 0.0, None, None, None, None);
            alive_set.insert(entity);
        }

        w.cleanup_dead(&alive_set);
        let capacity = w.cleanup_tracked_entities.capacity();
        assert!(capacity >= 32);
        assert!(w.cleanup_tracked_entities.is_empty());

        w.cleanup_dead(&alive_set);
        assert_eq!(w.cleanup_tracked_entities.capacity(), capacity);
        assert!(w.cleanup_tracked_entities.is_empty());
    }

    #[test]
    fn collect_events_reuses_pair_scratch_sets() {
        let mut w = RapierBackend2D::new();
        let static_rb = Rigidbody2D {
            body_type: BodyType::Static,
            ..Rigidbody2D::default()
        };
        let dynamic_rb = Rigidbody2D {
            gravity_scale: 0.0,
            ..Rigidbody2D::default()
        };
        let box_collider = Collider2D::rect(Vec2::ONE);
        let ball_collider = Collider2D::circle(0.5);

        let static_body = Entity::new(1, 1);
        let dynamic_body = Entity::new(2, 1);
        w.sync_entity(
            static_body,
            &static_rb,
            Vec2::ZERO,
            0.0,
            Some(&box_collider),
            None,
            None,
            None,
        );
        w.sync_entity(
            dynamic_body,
            &dynamic_rb,
            Vec2::ZERO,
            0.0,
            Some(&ball_collider),
            None,
            None,
            None,
        );

        let sensor = Entity::new(3, 1);
        let sensor_ball = Entity::new(4, 1);
        let sensor_props = ColliderProps2D {
            is_trigger: true,
            ..ColliderProps2D::default()
        };
        w.sync_entity(
            sensor,
            &static_rb,
            Vec2::new(10.0, 0.0),
            0.0,
            Some(&box_collider),
            Some(&sensor_props),
            None,
            None,
        );
        w.sync_entity(
            sensor_ball,
            &dynamic_rb,
            Vec2::new(10.0, 0.0),
            0.0,
            Some(&ball_collider),
            None,
            None,
            None,
        );

        w.step_simulation(1.0 / 60.0, Vec2::ZERO);
        assert!(w
            .pending_collision_events
            .iter()
            .any(|event| matches!(event.kind, CollisionEventKind2D::Enter)));
        assert!(w
            .pending_trigger_events
            .iter()
            .any(|event| matches!(event.kind, TriggerEventKind2D::Enter)));
        let collision_scratch_capacity = w.event_collision_pairs_scratch.capacity();
        let trigger_scratch_capacity = w.event_trigger_pairs_scratch.capacity();
        assert!(collision_scratch_capacity >= w.active_collisions.len());
        assert!(trigger_scratch_capacity >= w.active_triggers.len());
        assert!(w.event_collision_pairs_scratch.is_empty());
        assert!(w.event_trigger_pairs_scratch.is_empty());
        w.pending_collision_events.clear();
        w.pending_trigger_events.clear();

        w.step_simulation(1.0 / 60.0, Vec2::ZERO);
        assert_eq!(
            w.event_collision_pairs_scratch.capacity(),
            collision_scratch_capacity
        );
        assert_eq!(
            w.event_trigger_pairs_scratch.capacity(),
            trigger_scratch_capacity
        );
        assert!(w.event_collision_pairs_scratch.is_empty());
        assert!(w.event_trigger_pairs_scratch.is_empty());
        assert!(w
            .pending_collision_events
            .iter()
            .any(|event| matches!(event.kind, CollisionEventKind2D::Stay)));
        assert!(w
            .pending_trigger_events
            .iter()
            .any(|event| matches!(event.kind, TriggerEventKind2D::Stay)));
    }

    #[test]
    fn event_drain_iterators_reuse_pending_event_capacity() {
        let mut w = PhysicsWorld2D::from_backend(Box::new(RapierBackend2D::new()), Vec2::ZERO);
        let a = Entity::new(1, 1);
        let b = Entity::new(2, 1);

        let capacities = {
            let backend = w
                .backend_as_any_mut()
                .downcast_mut::<RapierBackend2D>()
                .expect("rapier backend");
            backend.pending_collision_events.reserve(4);
            backend.pending_trigger_events.reserve(4);
            backend.pending_collision_events.push(CollisionEvent2D {
                entity_a: a,
                entity_b: b,
                kind: CollisionEventKind2D::Enter,
                contact_points: SmallVec::new(),
                total_normal_impulse: 0.0,
                total_tangent_impulse: 0.0,
            });
            backend.pending_trigger_events.push(TriggerEvent2D {
                entity_a: a,
                entity_b: b,
                kind: TriggerEventKind2D::Enter,
            });
            (
                backend.pending_collision_events.capacity(),
                backend.pending_trigger_events.capacity(),
            )
        };
        w.pending_joint_break_events.reserve(4);
        let jb_capacity = w.pending_joint_break_events.capacity();
        w.pending_joint_break_events.push(JointBreakEvent2D {
            joint_entity: Entity::new(3, 1),
            body_a: a,
            body_b: b,
            breaking_force: 1.0,
            breaking_torque: 0.0,
        });

        {
            let backend = w
                .backend_as_any_mut()
                .downcast_mut::<RapierBackend2D>()
                .expect("rapier backend");
            assert_eq!(backend.drain_collision_events_iter().count(), 1);
            assert_eq!(backend.drain_trigger_events_iter().count(), 1);
        }
        assert_eq!(w.pending_joint_break_events.drain(..).count(), 1);

        let backend = w
            .backend_as_any()
            .downcast_ref::<RapierBackend2D>()
            .expect("rapier backend");
        assert!(backend.pending_collision_events.is_empty());
        assert!(backend.pending_trigger_events.is_empty());
        assert_eq!(backend.pending_collision_events.capacity(), capacities.0);
        assert_eq!(backend.pending_trigger_events.capacity(), capacities.1);
        assert!(w.pending_joint_break_events.is_empty());
        assert_eq!(w.pending_joint_break_events.capacity(), jb_capacity);
    }

    #[test]
    fn event_vector_drains_reuse_pending_event_capacity() {
        let mut w = PhysicsWorld2D::from_backend(Box::new(RapierBackend2D::new()), Vec2::ZERO);
        let a = Entity::new(1, 1);
        let b = Entity::new(2, 1);

        let capacities = {
            let backend = w
                .backend_as_any_mut()
                .downcast_mut::<RapierBackend2D>()
                .expect("rapier backend");
            backend.pending_collision_events.reserve(4);
            backend.pending_trigger_events.reserve(4);
            backend.pending_collision_events.push(CollisionEvent2D {
                entity_a: a,
                entity_b: b,
                kind: CollisionEventKind2D::Enter,
                contact_points: SmallVec::new(),
                total_normal_impulse: 0.0,
                total_tangent_impulse: 0.0,
            });
            backend.pending_trigger_events.push(TriggerEvent2D {
                entity_a: a,
                entity_b: b,
                kind: TriggerEventKind2D::Enter,
            });
            (
                backend.pending_collision_events.capacity(),
                backend.pending_trigger_events.capacity(),
            )
        };
        w.pending_joint_break_events.reserve(4);
        let jb_capacity = w.pending_joint_break_events.capacity();
        w.pending_joint_break_events.push(JointBreakEvent2D {
            joint_entity: Entity::new(3, 1),
            body_a: a,
            body_b: b,
            breaking_force: 1.0,
            breaking_torque: 0.0,
        });

        assert_eq!(w.drain_collision_events().len(), 1);
        assert_eq!(w.drain_trigger_events().len(), 1);
        assert_eq!(w.drain_joint_break_events().len(), 1);

        let backend = w
            .backend_as_any()
            .downcast_ref::<RapierBackend2D>()
            .expect("rapier backend");
        assert!(backend.pending_collision_events.is_empty());
        assert!(backend.pending_trigger_events.is_empty());
        assert_eq!(backend.pending_collision_events.capacity(), capacities.0);
        assert_eq!(backend.pending_trigger_events.capacity(), capacities.1);
        assert!(w.pending_joint_break_events.is_empty());
        assert_eq!(w.pending_joint_break_events.capacity(), jb_capacity);
    }

    #[test]
    fn combine_mode_into_rapier() {
        assert_eq!(
            combine_rule_2d(CombineMode2D::Average),
            CoefficientCombineRule::Average
        );
        assert_eq!(
            combine_rule_2d(CombineMode2D::Minimum),
            CoefficientCombineRule::Min
        );
        assert_eq!(
            combine_rule_2d(CombineMode2D::Maximum),
            CoefficientCombineRule::Max
        );
        assert_eq!(
            combine_rule_2d(CombineMode2D::Multiply),
            CoefficientCombineRule::Multiply
        );
    }
}
