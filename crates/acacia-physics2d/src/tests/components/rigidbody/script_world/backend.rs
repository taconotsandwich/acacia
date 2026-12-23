//! A backend that keeps the bodies a test builds by hand, so the script calls
//! can be watched reaching a built body and an unbuilt one.

use std::any::Any;
use std::collections::HashMap;

use acacia_core::Entity;
use acacia_physics_core::PhysicsLiveEntities;
use glam::Vec2;

use crate::backend::PhysicsBackend2D;
use crate::components::{Collider2D, ColliderProps2D, Joint2D, Rigidbody2D};
use crate::events::{CollisionEvent2D, TriggerEvent2D};
use crate::queries::{PhysicsHit2D, PhysicsOverlap2D, PhysicsQueryFilter2D, QueryShape2D};
use crate::resources::ForceEntry2D;

/// What a built body holds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Body {
    pub(super) linear_velocity: Vec2,
    pub(super) angular_velocity: f32,
    pub(super) asleep: bool,
}

#[derive(Default)]
pub(super) struct Bodies {
    pub(super) bodies: HashMap<Entity, Body>,
    collisions: Vec<CollisionEvent2D>,
    triggers: Vec<TriggerEvent2D>,
}

impl PhysicsBackend2D for Bodies {
    fn sync_entity(
        &mut self,
        _: Entity,
        _: &Rigidbody2D,
        _: Vec2,
        _: f32,
        _: Option<&Collider2D>,
        _: Option<&ColliderProps2D>,
    ) {
    }
    fn rebuild_collider(&mut self, _: Entity, _: &Collider2D, _: Option<&ColliderProps2D>) {}
    fn sync_child_collider(
        &mut self,
        _: Entity,
        _: Entity,
        _: &Collider2D,
        _: Option<&ColliderProps2D>,
        _: Vec2,
        _: f32,
    ) {
    }
    fn remove_body(&mut self, entity: Entity) {
        self.bodies.remove(&entity);
    }
    fn cleanup_dead(&mut self, _: &PhysicsLiveEntities) {}
    fn has_body(&self, entity: Entity) -> bool {
        self.bodies.contains_key(&entity)
    }
    fn has_collider(&self, _: Entity) -> bool {
        false
    }
    fn has_joint(&self, _: Entity) -> bool {
        false
    }
    fn body_count(&self) -> usize {
        self.bodies.len()
    }
    fn collider_count(&self) -> usize {
        0
    }
    fn joint_count(&self) -> usize {
        0
    }
    fn linear_velocity(&self, entity: Entity) -> Option<Vec2> {
        self.bodies.get(&entity).map(|body| body.linear_velocity)
    }
    fn angular_velocity(&self, entity: Entity) -> Option<f32> {
        self.bodies.get(&entity).map(|body| body.angular_velocity)
    }
    fn set_linear_velocity(&mut self, entity: Entity, velocity: Vec2) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.linear_velocity = velocity;
        }
    }
    fn set_angular_velocity(&mut self, entity: Entity, velocity: f32) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.angular_velocity = velocity;
        }
    }
    fn wake_up(&mut self, entity: Entity) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.asleep = false;
        }
    }
    fn tracked_entities(&self) -> Vec<Entity> {
        self.bodies.keys().copied().collect()
    }
    fn apply_force_entry(&mut self, _: &ForceEntry2D) {}
    fn step(&mut self, _: f32, _: Vec2) {}
    fn sync_joint(&mut self, _: Entity, _: Entity, _: Entity, _: &Joint2D) {}
    fn joint_break_magnitudes(&self, _: Entity, _: f32) -> Option<(f32, f32)> {
        None
    }
    fn remove_joint(&mut self, _: Entity) {}
    fn body_pose(&self, _: Entity) -> Option<(Vec2, f32)> {
        None
    }
    fn drain_collision_events(&mut self) -> Vec<CollisionEvent2D> {
        Vec::new()
    }
    fn drain_collision_events_iter(&mut self) -> std::vec::Drain<'_, CollisionEvent2D> {
        self.collisions.drain(..)
    }
    fn collision_events(&self) -> &[CollisionEvent2D] {
        &[]
    }
    fn drain_trigger_events(&mut self) -> Vec<TriggerEvent2D> {
        Vec::new()
    }
    fn drain_trigger_events_iter(&mut self) -> std::vec::Drain<'_, TriggerEvent2D> {
        self.triggers.drain(..)
    }
    fn trigger_events(&self) -> &[TriggerEvent2D] {
        &[]
    }
    fn raycast(&self, _: Vec2, _: Vec2, _: f32, _: PhysicsQueryFilter2D) -> Option<PhysicsHit2D> {
        None
    }
    fn raycast_all(&self, _: Vec2, _: Vec2, _: f32, _: PhysicsQueryFilter2D) -> Vec<PhysicsHit2D> {
        Vec::new()
    }
    fn shape_cast(
        &self,
        _: QueryShape2D,
        _: Vec2,
        _: f32,
        _: Vec2,
        _: f32,
        _: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
        None
    }
    fn depenetration(&self, _: QueryShape2D, _: Vec2, _: f32, _: f32, _: PhysicsQueryFilter2D) -> Vec2 {
        Vec2::ZERO
    }
    fn overlap_circle(&self, _: Vec2, _: f32, _: PhysicsQueryFilter2D) -> Vec<PhysicsOverlap2D> {
        Vec::new()
    }
    fn overlap_box(&self, _: Vec2, _: Vec2, _: f32, _: PhysicsQueryFilter2D) -> Vec<PhysicsOverlap2D> {
        Vec::new()
    }
    fn point_inside(&self, _: Vec2, _: PhysicsQueryFilter2D) -> Vec<PhysicsOverlap2D> {
        Vec::new()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
