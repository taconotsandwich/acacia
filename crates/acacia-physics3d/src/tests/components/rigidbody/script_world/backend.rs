//! A backend that keeps the bodies a test builds by hand, so the script calls
//! can be watched reaching a built body and an unbuilt one.

use std::any::Any;
use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::WorldTransform3D;
use glam::{Quat, Vec3};

use crate::backend::PhysicsBackend3D;
use crate::components::{Collider3D, ColliderProps3D, Joint3D, Rigidbody3D};
use crate::events::{CollisionEvent3D, TriggerEvent3D};
use crate::queries::{PhysicsHit3D, PhysicsOverlap3D, PhysicsQueryFilter3D, QueryShape3D};
use crate::resources::{ForceEntry3D, PhysicsSettings3D};

/// What a built body holds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Body {
    pub(super) linear_velocity: Vec3,
    pub(super) angular_velocity: Vec3,
    pub(super) asleep: bool,
    pub(super) target_position: Option<Vec3>,
    pub(super) target_rotation: Option<Quat>,
    pub(super) mass: f32,
    pub(super) center_of_mass: Vec3,
}

#[derive(Default)]
pub(super) struct Bodies {
    pub(super) bodies: HashMap<Entity, Body>,
}

impl PhysicsBackend3D for Bodies {
    fn sync_entity(
        &mut self,
        _: Entity,
        _: &Rigidbody3D,
        _: &WorldTransform3D,
        _: Option<&Collider3D>,
        _: Option<&ColliderProps3D>,
        _: &PhysicsSettings3D,
    ) {
    }
    fn rebuild_collider(&mut self, _: Entity, _: &Collider3D, _: Option<&ColliderProps3D>, _: bool) -> bool {
        false
    }
    fn sync_child_collider(
        &mut self,
        _: Entity,
        _: Entity,
        _: &Collider3D,
        _: Option<&ColliderProps3D>,
        _: Option<Vec3>,
    ) {
    }
    fn remove_body(&mut self, entity: Entity) {
        self.bodies.remove(&entity);
    }
    fn remove_collider(&mut self, _: Entity) {}
    fn cleanup_dead(&mut self, _: &mut dyn Iterator<Item = Entity>) {}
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
    fn tracked_entities(&self) -> Vec<Entity> {
        self.bodies.keys().copied().collect()
    }
    fn linear_velocity(&self, entity: Entity) -> Option<Vec3> {
        self.bodies.get(&entity).map(|body| body.linear_velocity)
    }
    fn angular_velocity(&self, entity: Entity) -> Option<Vec3> {
        self.bodies.get(&entity).map(|body| body.angular_velocity)
    }
    fn set_linear_velocity(&mut self, entity: Entity, velocity: Vec3) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.linear_velocity = velocity;
        }
    }
    fn set_angular_velocity(&mut self, entity: Entity, velocity: Vec3) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.angular_velocity = velocity;
        }
    }
    fn mass(&self, entity: Entity) -> Option<f32> {
        self.bodies.get(&entity).map(|body| body.mass)
    }
    fn is_sleeping(&self, entity: Entity) -> Option<bool> {
        self.bodies.get(&entity).map(|body| body.asleep)
    }
    fn wake_up(&mut self, entity: Entity) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.asleep = false;
        }
    }
    fn sleep(&mut self, entity: Entity) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            *body = Body {
                linear_velocity: Vec3::ZERO,
                angular_velocity: Vec3::ZERO,
                asleep: true,
                ..*body
            };
        }
    }
    fn center_of_mass(&self, entity: Entity) -> Option<Vec3> {
        self.bodies.get(&entity).map(|body| body.center_of_mass)
    }
    fn move_position(&mut self, entity: Entity, target: Vec3) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.target_position = Some(target);
        }
    }
    fn move_rotation(&mut self, entity: Entity, target: Quat) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.target_rotation = Some(target);
        }
    }
    fn body_pose(&self, _: Entity) -> Option<(Vec3, Quat)> {
        None
    }
    fn apply_force_entry(&mut self, _: &ForceEntry3D) {}
    fn step(&mut self, _: &PhysicsSettings3D) {}
    fn sync_joint(&mut self, _: Entity, _: Entity, _: Entity, _: &Joint3D) {}
    fn joint_break_magnitudes(&self, _: Entity, _: f32) -> Option<(f32, f32)> {
        None
    }
    fn remove_joint(&mut self, _: Entity) {}
    fn drain_collision_events(&mut self) -> Vec<CollisionEvent3D> {
        Vec::new()
    }
    fn drain_trigger_events(&mut self) -> Vec<TriggerEvent3D> {
        Vec::new()
    }
    fn collision_events(&self) -> &[CollisionEvent3D] {
        &[]
    }
    fn trigger_events(&self) -> &[TriggerEvent3D] {
        &[]
    }
    fn raycast(&self, _: Vec3, _: Vec3, _: f32, _: PhysicsQueryFilter3D) -> Option<PhysicsHit3D> {
        None
    }
    fn raycast_all(&self, _: Vec3, _: Vec3, _: f32, _: PhysicsQueryFilter3D) -> Vec<PhysicsHit3D> {
        Vec::new()
    }
    fn shape_cast(
        &self,
        _: QueryShape3D,
        _: Vec3,
        _: Quat,
        _: Vec3,
        _: f32,
        _: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        None
    }
    fn depenetration(&self, _: QueryShape3D, _: Vec3, _: Quat, _: f32, _: PhysicsQueryFilter3D) -> Vec3 {
        Vec3::ZERO
    }
    fn overlap_sphere(&self, _: Vec3, _: f32, _: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
        Vec::new()
    }
    fn overlap_box(&self, _: Vec3, _: Vec3, _: Quat, _: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
        Vec::new()
    }
    fn overlap_capsule(&self, _: Vec3, _: f32, _: f32, _: Quat, _: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
        Vec::new()
    }
    fn point_inside(&self, _: Vec3, _: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
        Vec::new()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
