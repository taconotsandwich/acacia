use std::any::Any;

use acacia_core::{Entity, PhysicsEventPhase, Vector2};
use acacia_physics_core::PhysicsLiveEntities;
use acacia_physics_rapier::dim2::{body_type_to_rapier, pos_angle_from_pose, pose_from_pos_angle, vec2_from_rapier};
use acacia_physics2d::backend::PhysicsBackend2D;
use acacia_physics2d::components::{Collider2D, ColliderShape2D, Joint2D, Rigidbody2D};
use acacia_physics2d::events::{CollisionEvent2D, TriggerEvent2D};
use acacia_physics2d::queries::{PhysicsHit2D, PhysicsOverlap2D, PhysicsQueryFilter2D};
use acacia_physics2d::resources::force_buffer::ForceEntry2D;
use smallvec::SmallVec;

use super::super::RapierBackend2D;
use super::super::builders::{
    apply_mass_override, body_matches, build_rapier_body, build_rapier_collider, build_rapier_joint_2d,
    compute_interaction_groups,
};
use super::queries;

impl PhysicsBackend2D for RapierBackend2D {
    fn sync_entity(
        &mut self,
        entity: Entity,
        rb: &Rigidbody2D,
        global_pos: Vector2,
        global_rot: f32,
        collider: Option<&Collider2D>,
    ) {
        let pose = pose_from_pos_angle(global_pos, global_rot);
        if let Some(body_handle) = self.lookup_body(entity) {
            let matches = self
                .core
                .rigid_body_set
                .get(body_handle)
                .is_some_and(|body| body_matches(body, rb, &pose));
            if !matches && let Some(body) = self.core.rigid_body_set.get_mut(body_handle) {
                body.set_position(pose, true);
                body.set_body_type(body_type_to_rapier(rb.body_type()), true);
                body.set_gravity_scale(rb.gravity_scale(), true);
                body.set_linear_damping(rb.linear_damping());
                body.set_angular_damping(rb.angular_damping());
                body.set_enabled_rotations(false, false, !rb.freeze_rotation(), true);
                body.set_enabled_translations(!rb.freeze_position().x, !rb.freeze_position().y, true);
                body.enable_ccd(rb.ccd_enabled());
            }
            match (collider, self.lookup_collider(entity)) {
                (Some(collider), Some(ch)) => {
                    let groups = compute_interaction_groups(Some(collider));
                    if self
                        .core
                        .collider_set
                        .get(ch)
                        .is_some_and(|col| col.collision_groups() != groups)
                        && let Some(col) = self.core.collider_set.get_mut(ch)
                    {
                        col.set_collision_groups(groups);
                    }
                }
                (None, Some(_)) => self.remove_collider(entity),
                (Some(collider), None) => self.insert_own_collider(entity, body_handle, collider),
                (None, None) => {}
            }
            apply_mass_override(rb.mass_override(), body_handle, self);
        } else {
            if self.lookup_collider(entity).is_some() {
                self.remove_collider(entity);
            }
            let body_handle = self.core.insert_body(entity, build_rapier_body(rb, pose));
            if let Some(collider) = collider {
                self.insert_own_collider(entity, body_handle, collider);
            }
            apply_mass_override(rb.mass_override(), body_handle, self);
        }
    }

    fn rebuild_collider(&mut self, entity: Entity, collider: &Collider2D) {
        let body_handle = self.lookup_body(entity).or_else(|| {
            let collider = self.lookup_collider(entity)?;
            self.core.collider_set.get(collider)?.parent()
        });
        let Some(body_handle) = body_handle else {
            return;
        };
        self.remove_collider(entity);
        self.insert_own_collider(entity, body_handle, collider);
    }

    fn sync_child_collider(
        &mut self,
        child_entity: Entity,
        parent_entity: Entity,
        collider: &Collider2D,
        local_pos: Vector2,
        local_rot: f32,
    ) {
        let Some(body_handle) = self.lookup_body(parent_entity) else {
            return;
        };
        if let Some(ch) = self.lookup_collider(child_entity) {
            let current_parent = self.core.collider_set.get(ch).and_then(|c| c.parent());
            if current_parent == Some(body_handle) {
                let col = self
                    .core
                    .collider_set
                    .get_mut(ch)
                    .expect("looked-up collider handle should remain valid");
                col.set_position_wrt_parent(pose_from_pos_angle(collider.offset() + local_pos, local_rot));
                col.set_collision_groups(compute_interaction_groups(Some(collider)));
                col.set_sensor(collider.is_trigger());
                col.set_friction(collider.friction());
                col.set_restitution(collider.restitution());
                return;
            }
            self.remove_collider(child_entity);
        }
        let Some(mut rapier_col) = build_rapier_collider(collider) else {
            return;
        };
        // An unparented collider's pose becomes its pose relative to the body
        // it is inserted on.
        rapier_col.set_position(pose_from_pos_angle(collider.offset() + local_pos, local_rot));
        self.core.insert_collider(child_entity, rapier_col, body_handle);
    }

    fn remove_body(&mut self, entity: Entity) {
        let pending_collisions = &mut self.pending_collision_events;
        let pending_triggers = &mut self.pending_trigger_events;
        self.core.remove_body(
            entity,
            true,
            |entity_a, entity_b| {
                pending_collisions.push(acacia_physics2d::engine::collision_event_2d(
                    entity_a,
                    entity_b,
                    PhysicsEventPhase::Exit,
                    SmallVec::new(),
                    0.0,
                    0.0,
                    Vector2::ZERO,
                ));
            },
            |entity_a, entity_b| {
                pending_triggers.push(acacia_physics2d::engine::trigger_event_2d(
                    entity_a,
                    entity_b,
                    PhysicsEventPhase::Exit,
                ));
            },
        );
    }

    fn cleanup_dead(&mut self, live: &PhysicsLiveEntities) {
        let pending_collisions = &mut self.pending_collision_events;
        let pending_triggers = &mut self.pending_trigger_events;
        self.core.cleanup_dead_live(
            live,
            |entity_a, entity_b| {
                pending_collisions.push(acacia_physics2d::engine::collision_event_2d(
                    entity_a,
                    entity_b,
                    PhysicsEventPhase::Exit,
                    SmallVec::new(),
                    0.0,
                    0.0,
                    Vector2::ZERO,
                ));
            },
            |entity_a, entity_b| {
                pending_triggers.push(acacia_physics2d::engine::trigger_event_2d(
                    entity_a,
                    entity_b,
                    PhysicsEventPhase::Exit,
                ));
            },
        );
    }

    fn has_body(&self, entity: Entity) -> bool {
        self.core.has_body(entity)
    }
    fn has_collider(&self, entity: Entity) -> bool {
        self.core.has_collider(entity)
    }
    fn has_joint(&self, entity: Entity) -> bool {
        self.core.has_joint(entity)
    }
    fn body_count(&self) -> usize {
        self.core.body_count()
    }
    fn sleeping_body_count(&self) -> usize {
        self.core.sleeping_body_count()
    }
    fn collider_count(&self) -> usize {
        self.core.collider_count()
    }
    fn joint_count(&self) -> usize {
        self.core.joint_count()
    }
    fn linear_velocity(&self, entity: Entity) -> Option<Vector2> {
        self.body(entity).map(|b| vec2_from_rapier(b.linvel()))
    }
    fn angular_velocity(&self, entity: Entity) -> Option<f32> {
        self.body(entity).map(|b| b.angvel())
    }
    fn set_linear_velocity(&mut self, entity: Entity, velocity: Vector2) {
        if let Some(body) = self.body_mut(entity) {
            body.set_linvel(acacia_physics_rapier::dim2::vec2_to_rapier(velocity), true);
        }
    }
    fn set_angular_velocity(&mut self, entity: Entity, velocity: f32) {
        if let Some(body) = self.body_mut(entity) {
            body.set_angvel(velocity, true);
        }
    }
    fn wake_up(&mut self, entity: Entity) {
        self.core.wake_up(entity);
    }
    fn move_position(&mut self, entity: Entity, target: Vector2) {
        if let Some(body) = self.body_mut(entity)
            && body.is_kinematic()
        {
            let (_, angle) = pos_angle_from_pose(body.next_position());
            body.set_next_kinematic_position(pose_from_pos_angle(target, angle));
        }
    }
    fn move_rotation(&mut self, entity: Entity, target: f32) {
        if let Some(body) = self.body_mut(entity)
            && body.is_kinematic()
        {
            let (pos, _) = pos_angle_from_pose(body.next_position());
            body.set_next_kinematic_position(pose_from_pos_angle(pos, target));
        }
    }
    fn tracked_entities(&self) -> Vec<Entity> {
        self.core.tracked_entities()
    }

    fn apply_force_entry(&mut self, entry: &ForceEntry2D) {
        let Some(body) = self.body_mut(entry.entity()) else {
            return;
        };
        let to_r = acacia_physics_rapier::dim2::vec2_to_rapier;
        match entry {
            ForceEntry2D::Force { force, .. } => body.add_force(to_r(*force), true),
            ForceEntry2D::Impulse { impulse, .. } => body.apply_impulse(to_r(*impulse), true),
            ForceEntry2D::Torque { torque, .. } => body.add_torque(*torque, true),
            ForceEntry2D::TorqueImpulse { impulse, .. } => body.apply_torque_impulse(*impulse, true),
            ForceEntry2D::ForceAtPoint { force, point, .. } => {
                body.add_force_at_point(to_r(*force), to_r(*point), true)
            }
            ForceEntry2D::ImpulseAtPoint { impulse, point, .. } => {
                body.apply_impulse_at_point(to_r(*impulse), to_r(*point), true)
            }
        }
    }

    fn step(&mut self, dt: f32, gravity: Vector2) {
        self.step_simulation(dt, gravity);
    }

    fn sync_joint(&mut self, joint_entity: Entity, body_a: Entity, body_b: Entity, joint: &Joint2D) {
        if self.has_joint(joint_entity) {
            return;
        }
        let Some(body_a_handle) = self.lookup_body(body_a) else {
            return;
        };
        let Some(body_b_handle) = self.lookup_body(body_b) else {
            return;
        };
        let mut rapier_joint = build_rapier_joint_2d(joint);
        rapier_joint.contacts_enabled = joint.enable_collision();
        self.insert_joint(joint_entity, body_a_handle, body_b_handle, rapier_joint);
    }

    fn joint_break_magnitudes(&self, joint_entity: Entity, inv_dt: f32) -> Option<(f32, f32)> {
        let handle = self.lookup_joint(joint_entity)?;
        let impulse_joint = self.core.impulse_joint_set.get(handle)?;
        let impulses = impulse_joint.impulses;
        let force_mag = Vector2::new(impulses.x, impulses.y).length() * inv_dt;
        let torque_mag = impulses.z.abs() * inv_dt;
        Some((force_mag, torque_mag))
    }

    fn remove_joint(&mut self, entity: Entity) {
        self.core.remove_joint(entity);
    }

    fn body_pose(&self, entity: Entity) -> Option<(Vector2, f32)> {
        let body = self.body(entity)?;
        Some(pos_angle_from_pose(body.position()))
    }

    fn drain_collision_events(&mut self) -> Vec<CollisionEvent2D> {
        let mut drained = Vec::with_capacity(self.pending_collision_events.len());
        drained.append(&mut self.pending_collision_events);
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
        drained.append(&mut self.pending_trigger_events);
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
        origin: Vector2,
        direction: Vector2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
        queries::raycast(self, origin, direction, max_distance, query)
    }

    fn raycast_all(
        &self,
        origin: Vector2,
        direction: Vector2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsHit2D> {
        queries::raycast_all(self, origin, direction, max_distance, query)
    }

    fn shape_cast(
        &self,
        shape: &ColliderShape2D,
        origin: Vector2,
        angle: f32,
        direction: Vector2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
        queries::shape_cast(self, shape, origin, angle, direction, max_distance, query)
    }

    fn depenetration(
        &self,
        shape: &ColliderShape2D,
        origin: Vector2,
        angle: f32,
        skin_width: f32,
        query: PhysicsQueryFilter2D,
    ) -> Vector2 {
        queries::depenetration(self, shape, origin, angle, skin_width, query)
    }

    fn overlap_circle(&self, center: Vector2, radius: f32, query: PhysicsQueryFilter2D) -> Vec<PhysicsOverlap2D> {
        queries::overlap_circle(self, center, radius, query)
    }

    fn overlap_box(
        &self,
        center: Vector2,
        half_extents: Vector2,
        angle: f32,
        query: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsOverlap2D> {
        queries::overlap_box(self, center, half_extents, angle, query)
    }

    fn point_inside(&self, point: Vector2, query: PhysicsQueryFilter2D) -> Vec<PhysicsOverlap2D> {
        queries::point_inside(self, point, query)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
