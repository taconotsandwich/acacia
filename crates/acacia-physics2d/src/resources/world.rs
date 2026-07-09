//! Per-world rapier2d simulation state (`PhysicsWorld2D`) and the multi-world
//! registry resource (`PhysicsWorlds2D`).

use acacia_core::Entity;
use acacia_ecs::Resource;
use glam::Vec2;
use hashbrown::{HashMap, HashSet};
use rapier2d::parry::query::ShapeCastOptions;
use rapier2d::prelude::*;
use smallvec::SmallVec;

use crate::components::{
    BodyType, Collider2D, ColliderProps2D, ForceMode2D, Rigidbody2D, World2DId,
};
use crate::conversions::pose_from_pos_angle;
use crate::events::{
    CollisionEvent2D, CollisionEventKind2D, ContactPoint2D, JointBreakEvent2D, TriggerEvent2D,
    TriggerEventKind2D,
};
use crate::layers::{CollisionMatrix2D, Layers2D};
use crate::queries::{
    OverlapHit2D, PhysicsHit2D, PhysicsQuery2D, QueryShape2D, QueryTriggerMode2D,
};
use crate::resources::force_buffer::ForceEntry2D;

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

/// One rapier2d simulation context plus ECS-Entity ↔ rapier-handle maps.
/// Per-world `gravity` is `pub` so callers can override per world
/// (plan deviation §2).
pub struct PhysicsWorld2D {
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
    /// Per-world gravity. Initialized from `Physics2DConfig.gravity` (or the
    /// registry's `default_gravity`) at world creation; user-mutable.
    pub gravity: Vec2,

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
    /// Filled by `collect_events` at the end of each `step`, drained by the
    /// publish system (or `PhysicsWorld2D::drain_collision_events`).
    pub(crate) pending_collision_events: Vec<CollisionEvent2D>,
    pub(crate) pending_trigger_events: Vec<TriggerEvent2D>,
    /// Filled by the joint-break-check system, drained by the publish system.
    pub(crate) pending_joint_break_events: Vec<JointBreakEvent2D>,
    cleanup_tracked_entities: Vec<Entity>,
}

impl PhysicsWorld2D {
    pub fn new(gravity: Vec2) -> Self {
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
            gravity,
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
            pending_joint_break_events: Vec::new(),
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

    /// Read the linear velocity of an entity's rigid body.
    pub fn linear_velocity(&self, entity: Entity) -> Option<Vec2> {
        self.get_body(entity).map(|b| b.linvel())
    }

    /// Read the angular velocity (scalar in 2D) of an entity's rigid body.
    pub fn angular_velocity(&self, entity: Entity) -> Option<f32> {
        self.get_body(entity).map(|b| b.angvel())
    }

    /// Set the linear velocity of an entity's rigid body.
    pub fn set_linear_velocity(&mut self, entity: Entity, velocity: Vec2) {
        if let Some(body) = self.get_body_mut(entity) {
            body.set_linvel(velocity, true);
        }
    }

    /// Set the angular velocity (scalar in 2D) of an entity's rigid body.
    pub fn set_angular_velocity(&mut self, entity: Entity, velocity: f32) {
        if let Some(body) = self.get_body_mut(entity) {
            body.set_angvel(velocity, true);
        }
    }

    /// Wake up a sleeping rigid body.
    pub fn wake_up(&mut self, entity: Entity) {
        if let Some(body) = self.get_body_mut(entity) {
            body.wake_up(true);
        }
    }

    pub fn body_count(&self) -> usize {
        self.entity_to_body.len()
    }

    pub fn collider_count(&self) -> usize {
        self.entity_to_collider.len()
    }

    /// Number of impulse joints currently tracked in this world.
    pub fn joint_count(&self) -> usize {
        self.entity_to_joint.len()
    }

    /// Look up the rapier joint handle for a `Joint2D`-bearing entity.
    pub fn lookup_joint(&self, entity: Entity) -> Option<ImpulseJointHandle> {
        self.entity_to_joint.get(&entity).copied()
    }

    /// Returns whether the given entity currently owns a live rapier joint.
    pub fn has_joint(&self, entity: Entity) -> bool {
        self.entity_to_joint.contains_key(&entity)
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

    /// Remove the rapier joint owned by an entity, if any.
    pub fn remove_joint(&mut self, entity: Entity) {
        if let Some(handle) = self.entity_to_joint.remove(&entity) {
            self.impulse_joint_set.remove(handle, true);
        }
    }

    /// Drain pending joint-break events accumulated since the last drain.
    pub fn drain_joint_break_events(&mut self) -> Vec<JointBreakEvent2D> {
        let mut drained = Vec::with_capacity(self.pending_joint_break_events.len());
        drained.extend(self.pending_joint_break_events.drain(..));
        drained
    }

    pub(crate) fn drain_joint_break_events_iter(
        &mut self,
    ) -> std::vec::Drain<'_, JointBreakEvent2D> {
        self.pending_joint_break_events.drain(..)
    }

    pub fn tracked_entities(&self) -> Vec<Entity> {
        self.entity_to_body.keys().copied().collect()
    }

    /// Remove the body, all its colliders, and clear all four reverse maps.
    /// Also emits synthetic Exit events for any active contact / trigger
    /// pairs this entity was participating in, then removes those pair keys.
    /// Mirrors `crates/acacia-physics/src/resources/world.rs:151-182`.
    pub fn remove_body(&mut self, entity: Entity) {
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

    /// Remove just a collider (not its parent body).
    pub fn remove_collider(&mut self, entity: Entity) {
        if let Some(ch) = self.entity_to_collider.remove(&entity) {
            self.collider_set
                .remove(ch, &mut self.island_manager, &mut self.rigid_body_set, true);
            self.collider_to_entity.remove(&ch);
        }
    }

    /// Drop bodies / colliders / joints for entities not in `alive`. Joints
    /// whose `entity_a` or `entity_b` is removed are dropped by rapier
    /// transitively (via `remove_body`'s `impulse_joint_set` argument); here
    /// we additionally:
    /// - Drop joint mappings for joint-owning entities that are themselves no
    ///   longer alive.
    /// - Walk `entity_to_joint` and remove any entries whose rapier handle is
    ///   no longer valid (those bodies were transitively removed above).
    pub fn cleanup_dead(&mut self, alive: &HashSet<Entity>) {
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

    /// Create or update the rapier body and (optional) collider for an entity.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_entity(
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

    /// Rebuild the rapier collider for an entity whose `Collider2D` shape (or
    /// `ColliderProps2D`) changed.
    pub fn rebuild_collider(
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

    /// Attach a `Collider2D`-only child entity's shape as an additional
    /// collider on a parent body. The child's `LocalTransform2D` (if any) is
    /// composed with `ColliderProps2D.offset` to position the collider in the
    /// body's local frame.
    ///
    /// If a collider already exists for `child_entity` (re-sync path), only
    /// the live properties that are cheap to refresh (collision groups,
    /// translation, rotation, sensor flag, friction, restitution) are
    /// updated — the underlying rapier shape is preserved. Shape mutations go
    /// through `rebuild_child_collider`.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_child_collider(
        &mut self,
        child_entity: Entity,
        body_handle: RigidBodyHandle,
        collider: &Collider2D,
        props: Option<&ColliderProps2D>,
        layers: Option<&Layers2D>,
        local_pos: Vec2,
        local_rot: f32,
        matrix: Option<&CollisionMatrix2D>,
    ) {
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

    /// Return every entity currently tracked as a child collider in this
    /// world (i.e., has a `ColliderHandle` but no `RigidBodyHandle`).
    pub fn tracked_child_collider_entities(&self) -> Vec<Entity> {
        self.entity_to_collider
            .keys()
            .copied()
            .filter(|e| !self.entity_to_body.contains_key(e))
            .collect()
    }

    /// Apply one force-buffer entry to this world's rapier body for the entity.
    pub fn apply_force_entry(&mut self, entry: &ForceEntry2D) {
        let entity = entry.entity();
        let Some(body_handle) = self.lookup_body(entity) else {
            return;
        };
        let Some(body) = self.rigid_body_set.get_mut(body_handle) else {
            return;
        };
        match entry {
            ForceEntry2D::Force { force, .. } => body.add_force(*force, true),
            ForceEntry2D::Impulse { impulse, .. } => body.apply_impulse(*impulse, true),
            ForceEntry2D::Torque { torque, .. } => body.add_torque(*torque, true),
            ForceEntry2D::TorqueImpulse { impulse, .. } => {
                body.apply_torque_impulse(*impulse, true)
            }
            ForceEntry2D::ForceAtPoint { force, point, .. } => {
                body.add_force_at_point(*force, *point, true)
            }
            ForceEntry2D::ImpulseAtPoint { impulse, point, .. } => {
                body.apply_impulse_at_point(*impulse, *point, true)
            }
        }
    }

    /// One rapier step at the supplied dt, then `collect_events`. Pure rapier
    /// on the step itself; `collect_events` reads back from the NarrowPhase
    /// and walks `active_collisions` / `active_triggers` to derive
    /// Enter / Stay / Exit events.
    pub fn step(&mut self, dt: f32) {
        self.integration_parameters.dt = dt;
        let g = self.gravity;
        self.pipeline.step(
            g,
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
                let normal = manifold.data.normal;
                for sc in &manifold.data.solver_contacts {
                    contact_points.push(ContactPoint2D {
                        position: sc.point,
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

    /// Drain and return all pending collision events since the last drain.
    pub fn drain_collision_events(&mut self) -> Vec<CollisionEvent2D> {
        let mut drained = Vec::with_capacity(self.pending_collision_events.len());
        drained.extend(self.pending_collision_events.drain(..));
        drained
    }

    /// Return pending collision events without draining them.
    pub fn collision_events(&self) -> &[CollisionEvent2D] {
        &self.pending_collision_events
    }

    pub(crate) fn drain_collision_events_iter(&mut self) -> std::vec::Drain<'_, CollisionEvent2D> {
        self.pending_collision_events.drain(..)
    }

    /// Drain and return all pending trigger events since the last drain.
    pub fn drain_trigger_events(&mut self) -> Vec<TriggerEvent2D> {
        let mut drained = Vec::with_capacity(self.pending_trigger_events.len());
        drained.extend(self.pending_trigger_events.drain(..));
        drained
    }

    /// Return pending trigger events without draining them.
    pub fn trigger_events(&self) -> &[TriggerEvent2D] {
        &self.pending_trigger_events
    }

    pub(crate) fn drain_trigger_events_iter(&mut self) -> std::vec::Drain<'_, TriggerEvent2D> {
        self.pending_trigger_events.drain(..)
    }

    // ---------------------------------------------------------------------
    // Queries (slice B1)
    // ---------------------------------------------------------------------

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

    pub fn raycast(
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
        let ray = Ray::new(origin, dir);
        let (handle, intersection) = pipeline.cast_ray_and_get_normal(&ray, max_distance, true)?;
        let entity = *self.collider_to_entity.get(&handle)?;
        Some(PhysicsHit2D {
            entity,
            point: ray.point_at(intersection.time_of_impact),
            normal: intersection.normal,
            distance: intersection.time_of_impact,
        })
    }

    pub fn raycast_all(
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
        let ray = Ray::new(origin, dir);
        let mut hits: Vec<PhysicsHit2D> = pipeline
            .intersect_ray(ray, max_distance, true)
            .filter_map(|(handle, _, intersection)| {
                let entity = self.collider_to_entity.get(&handle).copied()?;
                Some(PhysicsHit2D {
                    entity,
                    point: ray.point_at(intersection.time_of_impact),
                    normal: intersection.normal,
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

    pub fn shapecast(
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
        let (handle, hit) = match shape {
            QueryShape2D::Circle { radius } => {
                let s = Ball::new(radius);
                pipeline.cast_shape(&pose, dir, &s, options)?
            }
            QueryShape2D::Box { half_extents } => {
                let s = Cuboid::new(half_extents);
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
            point: hit.witness1,
            normal: hit.normal1,
            distance: hit.time_of_impact,
        })
    }

    /// Compute the minimal translation that pushes a query shape out of any
    /// colliders it currently overlaps. 2D mirror of
    /// `acacia_physics3d::resources::PhysicsWorld3D::depenetration`.
    ///
    /// For each overlapping collider a contact query yields the penetration
    /// depth and the world-space separation normal (pointing from the obstacle
    /// toward the query shape). Penetrations shallower than `skin_width` are
    /// ignored so a character resting flush does not jitter. When the contact
    /// query degenerates for a shape engulfed deep inside a large solid, the
    /// shape centre is projected onto the collider boundary as a fallback. The
    /// returned vector points out of the deepest contact per axis; the caller
    /// caps how much it applies per frame.
    pub fn depenetration(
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
            let mut separation = -contact.normal1;

            let (dir, push_dist) = if penetration > skin_width {
                let dir = separation.normalize_or_zero();
                (dir, penetration + skin_width)
            } else {
                let projection = collider
                    .shape()
                    .project_point(collider.position(), origin, false);
                if !projection.is_inside {
                    continue;
                }
                let to_surface = projection.point - origin;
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

    pub fn overlap_circle(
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

    pub fn overlap_box(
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
        let s = Cuboid::new(half_extents);
        pipeline
            .intersect_shape(pose, &s)
            .filter_map(|(handle, _)| {
                let entity = self.collider_to_entity.get(&handle).copied()?;
                Some(OverlapHit2D { entity })
            })
            .collect()
    }

    pub fn point_inside(&self, point: Vec2, query: PhysicsQuery2D) -> Vec<OverlapHit2D> {
        let filter = self.build_query_filter(query);
        let pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        pipeline
            .intersect_point(point)
            .filter_map(|(handle, _)| {
                let entity = self.collider_to_entity.get(&handle).copied()?;
                Some(OverlapHit2D { entity })
            })
            .collect()
    }
}

impl Resource for PhysicsWorld2D {}

/// Registry mapping `World2DId` → `PhysicsWorld2D`. World 0 is created at
/// plugin build time; additional worlds are created lazily on first sync.
pub struct PhysicsWorlds2D {
    worlds: HashMap<World2DId, PhysicsWorld2D>,
    cleanup_live_entities: HashSet<Entity>,
    /// Gravity applied to newly-created worlds. Set once at plugin build from
    /// `Physics2DConfig.gravity`. Runtime mutation does NOT retroactively
    /// affect existing worlds.
    pub default_gravity: Vec2,
}

impl Default for PhysicsWorlds2D {
    fn default() -> Self {
        Self {
            worlds: HashMap::new(),
            cleanup_live_entities: HashSet::new(),
            default_gravity: Vec2::new(0.0, -9.81),
        }
    }
}

impl Resource for PhysicsWorlds2D {}

impl PhysicsWorlds2D {
    pub fn get(&self, id: World2DId) -> Option<&PhysicsWorld2D> {
        self.worlds.get(&id)
    }

    pub fn get_mut(&mut self, id: World2DId) -> Option<&mut PhysicsWorld2D> {
        self.worlds.get_mut(&id)
    }

    /// Lazily creates a world with `default_gravity` if absent.
    pub fn get_or_default(&mut self, id: World2DId) -> &mut PhysicsWorld2D {
        let gravity = self.default_gravity;
        self.worlds
            .entry(id)
            .or_insert_with(|| PhysicsWorld2D::new(gravity))
    }

    pub fn contains(&self, id: World2DId) -> bool {
        self.worlds.contains_key(&id)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&World2DId, &mut PhysicsWorld2D)> {
        self.worlds.iter_mut()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&World2DId, &PhysicsWorld2D)> {
        self.worlds.iter()
    }

    pub(crate) fn cleanup_live_entities_mut(&mut self) -> &mut HashSet<Entity> {
        self.cleanup_live_entities.clear();
        &mut self.cleanup_live_entities
    }

    pub(crate) fn cleanup_dead_all(&mut self) {
        let alive = &self.cleanup_live_entities;
        for (_, world) in self.worlds.iter_mut() {
            world.cleanup_dead(alive);
        }
    }

    /// Step every world at the given `dt`.
    pub fn step_all(&mut self, dt: f32) {
        for (_, w) in self.worlds.iter_mut() {
            w.step(dt);
        }
    }
}

// -------------------------------------------------------------------------
// Helpers (private to the crate)
// -------------------------------------------------------------------------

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
            let points: Vec<Vec2> = vertices.to_vec();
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
        Collider2D::Edge { a, b } => ColliderBuilder::segment(*a, *b),
    };

    if let Some(props) = props {
        builder = builder
            .sensor(props.is_trigger)
            .density(props.density)
            .contact_skin(props.contact_skin)
            .translation(props.offset)
            .friction(props.material.friction)
            .restitution(props.material.restitution)
            // Honor PhysicsMaterial2D combine modes via rapier-native semantics.
            // (3D still uses rapier default Average; will converge later.)
            .friction_combine_rule(props.material.friction_combine.into())
            .restitution_combine_rule(props.material.restitution_combine.into());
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
    pw: &mut PhysicsWorld2D,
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

// `ForceMode2D` is consumed by `ForceBuffer2D::add` in slice A. This marker
// silences clippy / unused-import noise if a transient refactor drops the
// public re-export.
#[allow(dead_code)]
fn _force_mode_marker(_mode: ForceMode2D) {}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::Entity;

    #[test]
    fn world_starts_empty() {
        let w = PhysicsWorld2D::new(Vec2::new(0.0, -9.81));
        assert_eq!(w.body_count(), 0);
        assert_eq!(w.collider_count(), 0);
    }

    #[test]
    fn registry_lazy_creation() {
        let mut reg = PhysicsWorlds2D::default();
        assert!(!reg.contains(World2DId(0)));
        let _ = reg.get_or_default(World2DId(0));
        assert!(reg.contains(World2DId(0)));
        assert!(!reg.contains(World2DId(7)));
    }

    #[test]
    fn registry_default_gravity_propagates() {
        let mut reg = PhysicsWorlds2D {
            default_gravity: Vec2::new(0.0, -20.0),
            ..Default::default()
        };
        let w = reg.get_or_default(World2DId(3));
        assert_eq!(w.gravity, Vec2::new(0.0, -20.0));
    }

    #[test]
    fn sync_inserts_body() {
        let mut w = PhysicsWorld2D::new(Vec2::new(0.0, -9.81));
        let e = Entity::new(1, 1);
        let rb = Rigidbody2D::default();
        w.sync_entity(e, &rb, Vec2::new(0.0, 5.0), 0.0, None, None, None, None);
        assert_eq!(w.body_count(), 1);
        assert!(w.lookup_body(e).is_some());
    }

    #[test]
    fn sync_inserts_collider() {
        let mut w = PhysicsWorld2D::new(Vec2::new(0.0, -9.81));
        let e = Entity::new(1, 1);
        let rb = Rigidbody2D::default();
        let c = Collider2D::circle(0.5);
        w.sync_entity(e, &rb, Vec2::ZERO, 0.0, Some(&c), None, None, None);
        assert_eq!(w.body_count(), 1);
        assert_eq!(w.collider_count(), 1);
    }

    #[test]
    fn rebuild_collider_changes_shape() {
        let mut w = PhysicsWorld2D::new(Vec2::ZERO);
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
        let mut w = PhysicsWorld2D::new(Vec2::ZERO);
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
        let mut w = PhysicsWorld2D::new(Vec2::ZERO);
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
    fn physics_worlds_cleanup_alive_set_reuses_capacity() {
        let mut worlds = PhysicsWorlds2D::default();
        let capacity = {
            let alive = worlds.cleanup_live_entities_mut();
            for index in 0..64 {
                alive.insert(Entity::new(index, 1));
            }
            alive.capacity()
        };
        assert!(capacity >= 64);

        worlds.cleanup_dead_all();

        let alive = worlds.cleanup_live_entities_mut();
        assert_eq!(alive.capacity(), capacity);
        assert!(alive.is_empty());
    }

    #[test]
    fn collect_events_reuses_pair_scratch_sets() {
        let mut w = PhysicsWorld2D::new(Vec2::ZERO);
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

        w.step(1.0 / 60.0);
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

        w.step(1.0 / 60.0);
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
        let mut w = PhysicsWorld2D::new(Vec2::ZERO);
        let a = Entity::new(1, 1);
        let b = Entity::new(2, 1);

        w.pending_collision_events.reserve(4);
        w.pending_trigger_events.reserve(4);
        w.pending_joint_break_events.reserve(4);
        let capacities = (
            w.pending_collision_events.capacity(),
            w.pending_trigger_events.capacity(),
            w.pending_joint_break_events.capacity(),
        );

        w.pending_collision_events.push(CollisionEvent2D {
            entity_a: a,
            entity_b: b,
            kind: CollisionEventKind2D::Enter,
            contact_points: SmallVec::new(),
            total_normal_impulse: 0.0,
            total_tangent_impulse: 0.0,
        });
        w.pending_trigger_events.push(TriggerEvent2D {
            entity_a: a,
            entity_b: b,
            kind: TriggerEventKind2D::Enter,
        });
        w.pending_joint_break_events.push(JointBreakEvent2D {
            joint_entity: Entity::new(3, 1),
            body_a: a,
            body_b: b,
            breaking_force: 1.0,
            breaking_torque: 0.0,
        });

        assert_eq!(w.drain_collision_events_iter().count(), 1);
        assert_eq!(w.drain_trigger_events_iter().count(), 1);
        assert_eq!(w.drain_joint_break_events_iter().count(), 1);

        assert!(w.pending_collision_events.is_empty());
        assert!(w.pending_trigger_events.is_empty());
        assert!(w.pending_joint_break_events.is_empty());
        assert_eq!(w.pending_collision_events.capacity(), capacities.0);
        assert_eq!(w.pending_trigger_events.capacity(), capacities.1);
        assert_eq!(w.pending_joint_break_events.capacity(), capacities.2);
    }

    #[test]
    fn event_vector_drains_reuse_pending_event_capacity() {
        let mut w = PhysicsWorld2D::new(Vec2::ZERO);
        let a = Entity::new(1, 1);
        let b = Entity::new(2, 1);

        w.pending_collision_events.reserve(4);
        w.pending_trigger_events.reserve(4);
        w.pending_joint_break_events.reserve(4);
        let capacities = (
            w.pending_collision_events.capacity(),
            w.pending_trigger_events.capacity(),
            w.pending_joint_break_events.capacity(),
        );

        w.pending_collision_events.push(CollisionEvent2D {
            entity_a: a,
            entity_b: b,
            kind: CollisionEventKind2D::Enter,
            contact_points: SmallVec::new(),
            total_normal_impulse: 0.0,
            total_tangent_impulse: 0.0,
        });
        w.pending_trigger_events.push(TriggerEvent2D {
            entity_a: a,
            entity_b: b,
            kind: TriggerEventKind2D::Enter,
        });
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

        assert!(w.pending_collision_events.is_empty());
        assert!(w.pending_trigger_events.is_empty());
        assert!(w.pending_joint_break_events.is_empty());
        assert_eq!(w.pending_collision_events.capacity(), capacities.0);
        assert_eq!(w.pending_trigger_events.capacity(), capacities.1);
        assert_eq!(w.pending_joint_break_events.capacity(), capacities.2);
    }
}
